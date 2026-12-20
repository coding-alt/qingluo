use crate::config::*;
use crate::decision::DecisionEngine;
use crate::instant::InstantParser;
use crate::providers::demo::DemoProvider;
use crate::providers::presets::{curated_models, preset_by_id, vision_for, ModelInfo, Region};
use crate::providers::{ChatBackend, OpenAiCompat};
use crate::secrets::{resolve_secret, SecretStore};
use crate::store::Store;
use crate::types::*;
use qingluo_platform::Platform;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::{broadcast, oneshot};
use tokio_util::sync::CancellationToken;

pub struct CoreDeps {
    pub config: AppConfig,
    pub config_path: PathBuf,
    pub store: Arc<Store>,
    pub secrets: Arc<dyn SecretStore>,
    pub platform: Arc<dyn Platform>,
    pub data_dir: PathBuf,
    /// Test seam: when set, planning and risk decisions use this backend instead of the config.
    pub backend_override: Option<Arc<dyn ChatBackend>>,
}

impl CoreDeps {
    pub fn new(data_dir: PathBuf, platform: Arc<dyn Platform>, secrets: Arc<dyn SecretStore>) -> Result<Self, String> {
        let config_path = data_dir.join("config.json");
        let config = AppConfig::load_or_default(&config_path);
        let store = Arc::new(Store::open(&data_dir.join("qingluo.db"))?);
        Ok(Self { config, config_path, store, secrets, platform, data_dir, backend_override: None })
    }
}

#[derive(Clone)]
pub struct PlannerSetup {
    pub backend: Arc<dyn ChatBackend>,
    pub decider: Arc<DecisionEngine>,
    pub is_demo: bool,
    pub vision: bool,
    pub model: String,
    pub model_label: String,
    pub provider_name: String,
    pub norm1000: bool,
}

#[derive(Clone)]
pub struct ActiveTask {
    pub task_id: String,
    pub prompt: String,
    pub source: String,
    pub requested_mode: Mode,
    pub mode: Mode,
    pub target: Option<AppTarget>,
    pub private_app: Option<String>,
    pub cancel: CancellationToken,
    pub setup: PlannerSetup,
    pub direct_lines: Option<Vec<String>>,
}

pub(crate) struct RuntimeState {
    pub active: Option<ActiveTask>,
    pub companion: CompanionState,
}

pub(crate) struct ConfirmReply {
    pub approved: bool,
    pub reason: String,
}

pub struct CoreInner {
    pub(crate) config: RwLock<AppConfig>,
    pub(crate) config_path: PathBuf,
    pub(crate) store: Arc<Store>,
    pub(crate) secrets: Arc<dyn SecretStore>,
    pub(crate) platform: Arc<dyn Platform>,
    pub(crate) data_dir: PathBuf,
    pub(crate) events: broadcast::Sender<CoreEvent>,
    pub(crate) runtime: Mutex<RuntimeState>,
    pub(crate) instant: Mutex<InstantParser>,
    pub(crate) backend_override: Option<Arc<dyn ChatBackend>>,
    pub(crate) confirm_waiters: Mutex<HashMap<String, oneshot::Sender<ConfirmReply>>>,
    pub(crate) clock: crate::clock::ClockLog,
    /// Filled by later milestones (voice/TTS/live). Kept behind a mutex-free handle type.
    pub(crate) hooks: Mutex<CoreHooks>,
    pub(crate) control_slot: Mutex<Option<crate::control::ControlInfo>>,
    pub(crate) talk: Mutex<Option<crate::voice::TalkHandle>>,
    pub(crate) live: Mutex<Option<crate::live::LiveHandle>>,
}

/// Hooks the shell installs so the core can speak, play realtime audio and stop Live mode.
#[derive(Default)]
pub struct CoreHooks {
    pub speak: Option<Arc<dyn Fn(&str) + Send + Sync>>,
    pub stop_speaking: Option<Arc<dyn Fn() + Send + Sync>>,
    pub stop_live: Option<Arc<dyn Fn() + Send + Sync>>,
    pub is_speaking: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    pub live_active: bool,
}

pub type CoreHandle = Arc<CoreInner>;

fn now_ms() -> i64 { chrono::Utc::now().timestamp_millis() }

fn short_title(prompt: &str) -> String {
    let line = prompt.lines().next().unwrap_or("").trim();
    if line.chars().count() <= 28 { line.to_string() } else { format!("{}…", line.chars().take(28).collect::<String>()) }
}

impl CoreInner {
    pub fn new(deps: CoreDeps) -> Result<Arc<Self>, String> {
        let CoreDeps { config, config_path, store, secrets, platform, data_dir, backend_override } = deps;
        let (events, _) = broadcast::channel(512);
        let clock = crate::clock::ClockLog::new(data_dir.join("logs").join("runs"));
        Ok(Arc::new(Self {
            config: RwLock::new(config),
            config_path,
            store,
            secrets,
            platform,
            data_dir,
            events,
            runtime: Mutex::new(RuntimeState { active: None, companion: CompanionState::Idle }),
            instant: Mutex::new(InstantParser::new()),
            backend_override,
            confirm_waiters: Mutex::new(HashMap::new()),
            clock,
            hooks: Mutex::new(CoreHooks::default()),
            control_slot: Mutex::new(None),
            talk: Mutex::new(None),
            live: Mutex::new(None),
        }))
    }

    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> { self.events.subscribe() }
    pub fn set_hooks(&self, hooks: CoreHooks) { *self.hooks.lock().unwrap() = hooks; }
    pub fn emit(&self, ev: CoreEvent) { let _ = self.events.send(ev); }
    pub fn config(&self) -> AppConfig { self.config.read().unwrap().clone() }
    pub fn store(&self) -> &Arc<Store> { &self.store }
    pub fn platform(&self) -> &Arc<dyn Platform> { &self.platform }
    pub fn secrets(&self) -> &Arc<dyn SecretStore> { &self.secrets }
    pub fn data_dir(&self) -> &PathBuf { &self.data_dir }
    pub fn clock_log(&self) -> &crate::clock::ClockLog { &self.clock }

    pub(crate) fn set_companion(&self, state: CompanionState) {
        let mut rt = self.runtime.lock().unwrap();
        if rt.companion == state { return; }
        rt.companion = state;
        drop(rt);
        self.emit(CoreEvent::State { state });
    }

    pub fn companion_state(&self) -> CompanionState { self.runtime.lock().unwrap().companion }

    pub fn is_task_active(&self) -> bool { self.runtime.lock().unwrap().active.is_some() }

    pub fn active_task_snapshot(&self) -> Option<Task> {
        let id = self.runtime.lock().unwrap().active.as_ref().map(|a| a.task_id.clone())?;
        self.store.get_task(&id)
    }

    // ---------- config ----------
    pub fn set_config(&self, mut cfg: AppConfig) -> Result<AppConfig, String> {
        cfg.validate()?;
        cfg.normalize();
        if cfg.mode == Mode::Drive && !cfg.drive_allowed {
            return Err("「接管」模式会使用真实的鼠标和键盘。请先打开「设置 → 安全」，把「允许接管模式」开关打开（弹窗里点「我了解，允许」），再回到首页选择「接管」。".into());
        }
        {
            let mut c = self.config.write().unwrap();
            let old_mode = c.mode;
            std::mem::swap(&mut *c, &mut cfg);
            let changed_mode = old_mode != c.mode;
            let applied = c.clone();
            drop(c);
            applied.save(&self.config_path)?;
            if changed_mode { self.emit(CoreEvent::ModeChanged { mode: applied.mode }); }
        }
        self.emit(CoreEvent::ConfigChanged);
        Ok(self.config())
    }

    pub fn set_mode(&self, mode: Mode) -> Result<(), String> {
        if self.is_task_active() { return Err("有任务正在执行，请先停止再切换模式。".into()); }
        let mut cfg = self.config();
        if mode == Mode::Drive && !cfg.drive_allowed {
            return Err("「接管」模式会使用真实的鼠标和键盘。请先打开「设置 → 安全」，把「允许接管模式」开关打开（弹窗里点「我了解，允许」），再回到首页选择「接管」。".into());
        }
        if cfg.mode != mode {
            cfg.mode = mode;
            cfg.save(&self.config_path)?;
            *self.config.write().unwrap() = cfg;
            self.emit(CoreEvent::ModeChanged { mode });
            self.emit(CoreEvent::ConfigChanged);
        }
        Ok(())
    }

    // ---------- keys & providers ----------
    pub fn save_key(&self, account: &str, key: &str) -> Result<(), String> {
        let key = key.trim();
        if key.is_empty() { return Err("API Key 不能为空".into()); }
        self.secrets.set(account, key)
    }

    pub fn delete_key(&self, account: &str) -> Result<(), String> { self.secrets.delete(account) }

    pub fn has_key(&self, account: &str) -> bool { resolve_secret(self.secrets.as_ref(), account).is_some() }

    fn key_for(&self, account: &str, input: Option<&str>) -> Option<String> {
        if let Some(k) = input { let k = k.trim(); if !k.is_empty() { return Some(k.to_string()); } }
        resolve_secret(self.secrets.as_ref(), account)
    }

    pub async fn test_provider(&self, provider: &str, base_url: &str, model: &str, key_input: Option<&str>, extra_headers: BTreeMap<String, String>, protocol: Option<&str>) -> Result<String, String> {
        if provider == "demo" { return Ok("离线可用".into()); }
        let key = self.key_for(provider, key_input);
        if let Some(p) = preset_by_id(provider) {
            if p.needs_key && key.is_none() {
                return Err(format!("还没有填写「{}」的 API Key。", p.name));
            }
        }
        if base_url.trim().is_empty() { return Err("请先填写接口地址。".into()); }
        let client = OpenAiCompat::with_protocol(base_url, key, extra_headers, ApiProtocol::from_name(protocol));
        client.test(model).await.map(|t| format!("连接成功，模型回复：{t}")).map_err(|e| e.0)
    }

    /// Fetches models from the provider's `/models` endpoint. Never invents a fallback list:
    /// the UI only shows models that the configured endpoint actually exposes.
    pub async fn fetch_models(&self, provider: &str, base_url: &str, key_input: Option<&str>, protocol: Option<&str>) -> (Vec<ModelInfo>, Option<String>) {
        if provider == "demo" { return (curated_models("demo"), None); }
        if base_url.trim().is_empty() { return (vec![], Some("请填写接口地址".into())); }
        let key = self.key_for(provider, key_input);
        let client = OpenAiCompat::with_protocol(base_url, key, BTreeMap::new(), ApiProtocol::from_name(protocol));
        match client.list_models().await {
            Ok(list) => (list, None),
            Err(e) => (vec![], Some(e.0)),
        }
    }

    pub fn resolve_planner(&self, cfg: &AppConfig) -> PlannerSetup {
        if let Some(b) = &self.backend_override {
            let vision = cfg.planner.vision_override.unwrap_or_else(|| vision_for(&cfg.planner.provider, &cfg.planner.model));
            let name = b.name();
            return PlannerSetup {
                backend: b.clone(),
                decider: Arc::new(DecisionEngine::local()),
                is_demo: false,
                vision,
                model: cfg.planner.model.clone(),
                model_label: format!("{} · {}", name, cfg.planner.model),
                provider_name: name,
                norm1000: false,
            };
        }
        let p = &cfg.planner;
        let preset = preset_by_id(&p.provider);
        let key = resolve_secret(self.secrets.as_ref(), &p.key_account());
        let demo = |reason: &str| -> PlannerSetup {
            PlannerSetup {
                backend: Arc::new(DemoProvider),
                decider: Arc::new(DecisionEngine::local()),
                is_demo: true,
                vision: false,
                model: "demo:scripted".into(),
                model_label: "演示模型（离线）".into(),
                provider_name: reason.to_string(),
                norm1000: false,
            }
        };
        if p.provider == "demo" { return demo("演示模型"); }
        let needs_base = p.base_url.trim().is_empty();
        let needs_key = preset.map(|x| x.needs_key).unwrap_or(false);
        if needs_base { return demo("未配置接口地址"); }
        if needs_key && key.is_none() {
            return demo(preset.map(|x| x.name).unwrap_or("未配置密钥"));
        }
        let backend: Arc<dyn ChatBackend> = Arc::new(OpenAiCompat::with_protocol(&p.base_url, key, p.extra_headers.clone(), p.protocol));
        // Decider: only use an LLM when explicitly configured and usable; otherwise offline heuristics.
        let decider = if cfg.decider.mode == DeciderMode::Llm && !cfg.decider.provider.model.trim().is_empty() {
            let d = &cfg.decider.provider;
            let dkey = resolve_secret(self.secrets.as_ref(), &d.key_account());
            let dbase = if d.base_url.trim().is_empty() { preset_by_id(&d.provider).map(|x| x.base_url.to_string()).unwrap_or_default() } else { d.base_url.clone() };
            if dbase.trim().is_empty() || dkey.is_none() {
                Arc::new(DecisionEngine::local())
            } else {
                Arc::new(DecisionEngine::llm(Arc::new(OpenAiCompat::with_protocol(&dbase, dkey, d.extra_headers.clone(), d.protocol)), d.model.clone()))
            }
        } else {
            Arc::new(DecisionEngine::local())
        };
        let vision = cfg.planner.vision_override.unwrap_or_else(|| vision_for(&p.provider, &p.model));
        let pname = preset.map(|x| x.name).unwrap_or("自定义服务");
        let coord_base = if p.base_url.trim().is_empty() { preset.map(|x| x.base_url).unwrap_or("") } else { p.base_url.as_str() };
        PlannerSetup {
            backend,
            decider,
            is_demo: false,
            vision,
            model: p.model.clone(),
            model_label: format!("{} · {}", preset.map(|x| x.short).unwrap_or("自定义"), p.model),
            provider_name: pname.to_string(),
            norm1000: crate::providers::norm1000_endpoint(coord_base),
        }
    }

    // ---------- tasks ----------
    pub fn submit_task(self: &Arc<Self>, prompt: &str, source: &str) -> Result<Task, String> {
        self.submit_internal(prompt, source, None, None)
    }

    /// Like `submit_task` but runs this task in `mode` instead of the configured default.
    pub fn submit_task_with_mode(self: &Arc<Self>, prompt: &str, source: &str, mode: Option<Mode>) -> Result<Task, String> {
        self.submit_internal(prompt, source, None, mode)
    }

    /// Execute explicit command lines (used by MCP `act`) through the same safety gate and modes.
    pub fn submit_command_lines(self: &Arc<Self>, lines: Vec<String>, mode_override: Option<Mode>, source: &str) -> Result<Task, String> {
        let cleaned: Vec<String> = lines.into_iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        if cleaned.is_empty() { return Err("没有提供要执行的命令。".into()); }
        let title = format!("外部命令：{}", cleaned[0].chars().take(20).collect::<String>());
        self.submit_internal(&title, source, Some(cleaned), mode_override)
    }

    fn submit_internal(self: &Arc<Self>, prompt: &str, source: &str, direct_lines: Option<Vec<String>>, mode_override: Option<Mode>) -> Result<Task, String> {
        let prompt = prompt.trim();
        if prompt.is_empty() { return Err("请先告诉轻落要做什么。".into()); }
        if prompt.chars().count() > 4000 { return Err("请求太长了，请控制在 4000 字以内。".into()); }
        if self.is_task_active() { return Err("当前任务尚未结束。".into()); }
        let cfg = self.config();
        let requested_mode = mode_override.unwrap_or(cfg.mode);
        if requested_mode == Mode::Drive && !cfg.drive_allowed { return Err("「接管」模式会使用真实的鼠标和键盘。请先打开「设置 → 安全」，把「允许接管模式」开关打开（弹窗里点「我了解，允许」），再回到首页选择「接管」。".into()); }
        let setup = self.resolve_planner(&cfg);
        let effective_mode = if setup.is_demo { Mode::DryRun } else { requested_mode };
        let active_target = resolve_target(self.platform.as_ref());
        let private_app = if cfg.privacy_mode == PrivacyMode::Private { cfg.private_app.clone() } else { None };
        let target = if let Some(app_name) = &private_app {
            let targets = self.platform.list_targets().unwrap_or_default();
            let needle = app_name.to_ascii_lowercase();
            let found = targets.into_iter().find(|t| {
                let a = t.app_name.to_ascii_lowercase();
                a == needle || a.contains(&needle) || needle.contains(&a) || t.title.to_ascii_lowercase().contains(&needle)
            });
            match found {
                Some(t) => Some(t),
                None => return Err(format!("私有模式的目标应用「{app_name}」没有在运行。请先打开它，或到「设置 → 隐私」切换为整屏模式。")),
            }
        } else {
            active_target
        };
        let task_id = format!("t-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
        let created_at = now_ms();
        let task = Task {
            id: task_id.clone(),
            title: short_title(prompt),
            prompt: prompt.to_string(),
            mode: effective_mode,
            source: source.to_string(),
            target_app: target.as_ref().map(|t| t.app_name.clone()).or_else(|| private_app.clone()),
            status: TaskStatus::Pending,
            summary: None,
            created_at,
            finished_at: None,
            duration_ms: None,
            steps: vec![],
            routine_saved: false,
        };
        let active = ActiveTask {
            task_id: task_id.clone(),
            prompt: prompt.to_string(),
            source: source.to_string(),
            requested_mode,
            mode: effective_mode,
            target,
            private_app,
            cancel: CancellationToken::new(),
            setup: setup.clone(),
            direct_lines: direct_lines.clone(),
        };
        {
            let mut rt = self.runtime.lock().unwrap();
            if rt.active.is_some() { return Err("当前任务尚未结束。".into()); }
            rt.active = Some(active);
            rt.companion = CompanionState::Thinking;
        }
        if let Err(e) = self.store.create_task(&task) {
            self.runtime.lock().unwrap().active = None;
            self.set_companion(CompanionState::Idle);
            return Err(format!("保存任务失败：{e}"));
        }
        // A new task starts on a clean HUD: stale answer cards / annotations would otherwise
        // cover the screen in captures and intercept real mouse clicks in Drive mode.
        self.emit(CoreEvent::DrawCleared);
        self.emit(CoreEvent::State { state: CompanionState::Thinking });
        self.emit(CoreEvent::TaskUpdated { task: task.clone() });
        if setup.is_demo {
            let msg = if cfg.planner.provider == "demo" {
                "正在使用演示模型，仅支持预演。".to_string()
            } else {
                "尚未配置模型，当前仅支持预演。".to_string()
            };
            self.emit(CoreEvent::Notice { level: "info".into(), message: msg });
        }
        let core = self.clone();
        let tid = task.id.clone();
        tokio::spawn(async move { crate::orchestrator::run_task(core, tid).await; });
        Ok(task)
    }

    pub fn stop_task(&self) {
        let active = self.runtime.lock().unwrap().active.clone();
        if let Some(a) = active {
            a.cancel.cancel();
        }
        self.emit(CoreEvent::DrawCleared);
        let stop_speaking = self.hooks.lock().unwrap().stop_speaking.clone();
        if let Some(f) = stop_speaking { f(); }
    }

    /// Esc pressed twice within one second: stop everything (task, Live, speech, drawings).
    pub fn handle_escape(&self) {
        self.discard_talk();
        let live_active = self.hooks.lock().unwrap().live_active;
        if live_active {
            self.stop_live();
        }
        self.stop_task();
        self.emit(CoreEvent::DrawCleared);
        if !self.is_task_active() {
            // Give a visible acknowledgement that the stop key was received.
            self.emit(CoreEvent::Notice { level: "info".into(), message: "已停止并清空屏幕标记。".into() });
            self.set_companion(CompanionState::Idle);
        }
    }

    /// Global input listener: in DryRun/Drive modes, user input takes over and cancels the task.
    pub fn handle_user_input(&self, input: &UserInput) {
        if input.agent { return; }
        let cfg = self.config();
        let active = self.runtime.lock().unwrap().active.clone();
        let Some(a) = active else { return; };
        if cfg.pointer_tolerance == PointerTolerance::Assistive && input.kind == "pointer_move" { return; }
        if matches!(a.mode, Mode::DryRun | Mode::Drive) && !a.cancel.is_cancelled() {
            a.cancel.cancel();
            self.emit(CoreEvent::Notice { level: "info".into(), message: "检测到你的操作，已停止任务并把控制权交还给你。".into() });
        }
    }

    /// Resolve a pending confirmation. Returns false if it already timed out or was stopped.
    pub fn confirm(&self, id: &str, approved: bool, reason: Option<&str>) -> bool {
        let tx = self.confirm_waiters.lock().unwrap().remove(id);
        match tx {
            Some(tx) => {
                let reason = reason.map(|s| s.to_string()).unwrap_or_else(|| if approved { "你点击了「立即执行」".into() } else { "你点击了「取消」".into() });
                let _ = tx.send(ConfirmReply { approved, reason });
                true
            }
            None => false,
        }
    }

    pub fn control_dir(&self) -> PathBuf { self.data_dir.clone() }
}

/// 轻落自己的进程 pid：主窗口聚焦时平台报告的前台应用就是轻落本身。
pub fn is_self_target(t: &AppTarget) -> bool { t.pid == std::process::id() }

/// 当前真正应该操作的目标应用：前台不是轻落时用前台应用；
/// 用户在轻落主窗口里输入任务时前台是轻落自己，此时改用轻落背后的应用，绝不把轻落当成操作对象。
pub fn resolve_target(platform: &dyn Platform) -> Option<AppTarget> {
    if let Ok(Some(t)) = platform.active_target() {
        if usable_target(&t) { return Some(t); }
    }
    platform.target_behind_self().ok().flatten().filter(usable_target)
}

/// 能作为操作目标的应用：不是轻落自己，也不是系统权限弹窗/通知中心这类助手进程。
pub fn usable_target(t: &AppTarget) -> bool {
    if is_self_target(t) || t.app_name.trim().is_empty() { return false; }
    !matches!(t.app_name.to_ascii_lowercase().as_str(),
        "universalaccessauthwarn" | "usernotificationcenter" | "coreservicesuiagent" | "control center" | "window server" | "notification center" | "loginwindow")
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    use crate::providers::{ChatRequest, ProviderError, StreamEvent};
    use qingluo_platform::MockPlatform;
    use std::future::Future;
    use std::pin::Pin;
    use tokio::sync::mpsc::UnboundedSender;

    /// Scriptable backend: records every request and streams the scripted reply for the call number.
    pub struct ScriptedBackend {
        pub replies: Mutex<Vec<Vec<String>>>,
        pub requests: Mutex<Vec<ChatRequest>>,
        pub delay_ms: u64,
    }

    impl ScriptedBackend {
        pub fn new(replies: Vec<Vec<String>>) -> Arc<Self> {
            Arc::new(Self { replies: Mutex::new(replies), requests: Mutex::new(vec![]), delay_ms: 0 })
        }
        pub fn sequential(replies: Vec<&str>) -> Arc<Self> { Self::new(vec![replies.into_iter().map(|s| s.to_string()).collect()]) }
        pub fn requests(&self) -> Vec<ChatRequest> { self.requests.lock().unwrap().clone() }
    }

    impl ChatBackend for ScriptedBackend {
        fn stream_chat<'a>(&'a self, req: ChatRequest, tx: UnboundedSender<StreamEvent>) -> Pin<Box<dyn Future<Output = Result<(), ProviderError>> + Send + 'a>> {
            Box::pin(async move {
                self.requests.lock().unwrap().push(req.clone());
                let lines = {
                    let mut r = self.replies.lock().unwrap();
                    if r.is_empty() { vec![] } else if r.len() == 1 { r[0].clone() } else { r.remove(0) }
                };
                for l in lines {
                    if tx.send(StreamEvent::Delta(format!("{l}\n"))).is_err() { break; }
                    if self.delay_ms > 0 { tokio::time::sleep(std::time::Duration::from_millis(self.delay_ms)).await; }
                    tokio::task::yield_now().await;
                }
                let _ = tx.send(StreamEvent::Done);
                Ok(())
            })
        }
        fn complete<'a>(&'a self, _req: ChatRequest) -> Pin<Box<dyn Future<Output = Result<String, ProviderError>> + Send + 'a>> {
            Box::pin(async { Ok("{}".into()) })
        }
        fn name(&self) -> String { "测试模型".into() }
    }

    pub fn test_core_with(mode: Mode, backend: Arc<dyn ChatBackend>, configure: impl FnOnce(&mut AppConfig)) -> (Arc<CoreInner>, Arc<MockPlatform>, Arc<Store>, PathBuf) {
        let platform = Arc::new(MockPlatform::demo());
        let dir = std::env::temp_dir().join(format!("qingluo-core-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = AppConfig::default();
        cfg.mode = mode;
        if mode == Mode::Drive { cfg.drive_allowed = true; }
        cfg.planner.provider = "custom".into();
        cfg.planner.base_url = "http://override.invalid/v1".into();
        cfg.planner.model = "test-model".into();
        configure(&mut cfg);
        let store = Arc::new(Store::open(&dir.join("qingluo.db")).unwrap());
        let deps = CoreDeps { config: cfg, config_path: dir.join("config.json"), store: store.clone(), secrets: Arc::new(crate::secrets::MemoryStore::new()), platform: platform.clone(), data_dir: dir.clone(), backend_override: Some(backend) };
        (CoreInner::new(deps).unwrap(), platform, store, dir)
    }

    pub fn test_core(mode: Mode) -> (Arc<CoreInner>, Arc<MockPlatform>, Arc<Store>, PathBuf) {
        test_core_with(mode, ScriptedBackend::new(vec![]), |_| {})
    }

    pub async fn wait_for<F: Fn(&CoreEvent) -> bool>(rx: &mut broadcast::Receiver<CoreEvent>, pred: F, timeout_ms: u64) -> Option<CoreEvent> {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            if left.is_zero() { return None; }
            match tokio::time::timeout(left, rx.recv()).await {
                Ok(Ok(ev)) => if pred(&ev) { return Some(ev); },
                Ok(Err(broadcast::error::RecvError::Lagged(_))) => continue,
                _ => return None,
            }
        }
    }

    pub async fn wait_task_finished(rx: &mut broadcast::Receiver<CoreEvent>, task_id: &str, timeout_ms: u64) -> Option<(TaskStatus, String)> {
        match wait_for(rx, |e| matches!(e, CoreEvent::TaskFinished { task_id: id, .. } if id == task_id), timeout_ms).await {
            Some(CoreEvent::TaskFinished { status, summary, .. }) => Some((status, summary)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod escape_tests {
    use super::*;
    use crate::core::test_support::test_core;

    #[test]
    fn handle_escape_does_not_deadlock_when_live_stop_hook_reenters_core() {
        let (core, _p, _s, _d) = test_core(Mode::DryRun);
        let core_hook = core.clone();
        let stop_live_hook: Arc<dyn Fn() + Send + Sync> = Arc::new(move || { core_hook.stop_live(); });
        {
            let mut h = core.hooks.lock().unwrap();
            h.live_active = true;
            h.stop_live = Some(stop_live_hook);
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            core.handle_escape();
            let _ = tx.send(());
        });
        assert!(rx.recv_timeout(std::time::Duration::from_secs(2)).is_ok(), "handle_escape deadlocked");
    }
}

#[cfg(test)]
mod drive_hint_tests {
    use super::*;

    #[test]
    fn drive_refusal_tells_user_exactly_which_switch_to_turn_on() {
        let (core, _platform, _store, _dir) = crate::core::test_support::test_core(Mode::DryRun);
        let err = core.set_mode(Mode::Drive).unwrap_err();
        assert!(err.contains("设置 → 安全"), "应说明设置位置：{err}");
        assert!(err.contains("允许接管模式") && err.contains("开关"), "应点名具体开关：{err}");
        assert!(err.contains("我了解，允许"), "应说明确认弹窗怎么点：{err}");

        let err2 = core.submit_task_with_mode("随便点一下", "text", Some(Mode::Drive)).unwrap_err();
        assert!(err2.contains("允许接管模式"), "{err2}");

        let mut cfg = core.config();
        cfg.mode = Mode::Drive;
        let err3 = core.set_config(cfg).unwrap_err();
        assert!(err3.contains("允许接管模式"), "{err3}");
    }
}
