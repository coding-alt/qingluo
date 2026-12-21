use crate::state::{notice, refresh_tts, AppState};
use qingluo_core::config::{AppConfig, TtsEngine as TtsEngineKind};
use qingluo_core::providers::{curated_models, preset_by_id, presets_view, ModelInfo};
use qingluo_core::secrets::resolve_secret;
use qingluo_core::types::*;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannerView {
    provider: String,
    model: String,
    model_label: String,
    provider_name: String,
    is_demo: bool,
    vision: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    version: &'static str,
    os: &'static str,
    arch: &'static str,
    data_dir: String,
    config: AppConfig,
    mode: Mode,
    companion: CompanionState,
    active_task: Option<Task>,
    tasks: Vec<Task>,
    routines: Vec<Routine>,
    notes: Vec<AppNote>,
    memories: Vec<MemoryItem>,
    presets: Vec<serde_json::Value>,
    permissions: Permissions,
    targets: Vec<AppTarget>,
    control: Option<qingluo_core::control::ControlInfo>,
    live_active: bool,
    talking: bool,
    speech_models: Vec<qingluo_core::voice::models::SpeechModelStatus>,
    has_keys: BTreeMap<String, bool>,
    planner: PlannerView,
    pending_confirm: Option<ConfirmRequest>,
    shortcut_error: Option<String>,
}

fn build_bootstrap(state: &AppState) -> Bootstrap {
    let core = &state.core;
    let cfg = core.config();
    let perms = core.platform().permissions();
    let setup = core.resolve_planner(&cfg);
    let mut has_keys = BTreeMap::new();
    for p in qingluo_core::providers::PRESETS {
        has_keys.insert(p.id.to_string(), core.has_key(p.id));
    }
    for acct in [cfg.planner.key_account(), cfg.stt.key_account(), cfg.tts.key_account(), cfg.decider.provider.key_account()] {
        if !acct.is_empty() { has_keys.insert(acct.clone(), core.has_key(&acct)); }
    }
    if let Some(g) = &cfg.grounder { let a = g.key_account(); if !a.is_empty() { has_keys.insert(a.clone(), core.has_key(&a)); } }
    let tasks = core.store().list_tasks(None).into_iter().take(60).collect();
    Bootstrap {
        version: env!("CARGO_PKG_VERSION"),
        os: if cfg!(target_os = "windows") { "windows" } else { "macos" },
        arch: std::env::consts::ARCH,
        data_dir: state.data_dir.to_string_lossy().to_string(),
        mode: cfg.mode,
        companion: core.companion_state(),
        active_task: core.active_task_snapshot(),
        tasks,
        routines: core.store().list_routines(),
        notes: core.store().list_notes(),
        memories: core.store().list_memories(),
        presets: presets_view(),
        permissions: perms,
        targets: core.platform().list_targets().unwrap_or_default(),
        control: core.control_info(),
        live_active: core.is_live_active(),
        talking: core.is_talking(),
        speech_models: qingluo_core::voice::models::list(&state.data_dir),
        has_keys,
        planner: PlannerView {
            provider: cfg.planner.provider.clone(),
            model: setup.model.clone(),
            model_label: setup.model_label.clone(),
            provider_name: setup.provider_name.clone(),
            is_demo: setup.is_demo,
            vision: setup.vision,
        },
        pending_confirm: state.pending_confirm.lock().unwrap().clone(),
        shortcut_error: state.shortcut_error.lock().unwrap().clone(),
        config: cfg,
    }
}

/// 启动时读取配置/钥匙串可能触发系统「允许访问钥匙串」弹窗。放到阻塞线程池里执行，
/// 避免主线程被弹窗卡住（否则用户还没点弹窗，界面就已经无响应）。
#[tauri::command]
pub async fn bootstrap(app: AppHandle) -> Result<Bootstrap, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        build_bootstrap(&state)
    })
    .await
    .map_err(|e| format!("读取应用状态失败：{e}"))
}

#[tauri::command]
pub async fn set_config(app: AppHandle, state: State<'_, AppState>, config: AppConfig) -> Result<AppConfig, String> {
    let old = state.core.config();
    let saved = state.core.set_config(config)?;
    refresh_tts(&state.core, &state.tts);
    if old.shortcut != saved.shortcut {
        if let Err(e) = crate::shortcut::register(&app, &saved.shortcut) {
            *state.shortcut_error.lock().unwrap() = Some(e.clone());
            notice(&app, "warn", format!("设置已保存，但快捷键没有生效：{e}"));
        }
    }
    if old.autostart != saved.autostart {
        use tauri_plugin_autostart::ManagerExt;
        let res = if saved.autostart { app.autolaunch().enable() } else { app.autolaunch().disable() };
        if let Err(e) = res {
            notice(&app, "warn", format!("开机自启设置没有生效：{e}"));
        }
    }
    Ok(saved)
}

#[tauri::command]
pub async fn save_api_key(app: AppHandle, account: String, key: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        state.core.save_key(&account, &key)?;
        refresh_tts(&state.core, &state.tts);
        let _ = app.emit("core-event", CoreEvent::ConfigChanged);
        Ok(())
    })
    .await
    .map_err(|e| format!("保存密钥失败：{e}"))?
}

#[tauri::command]
pub async fn delete_api_key(app: AppHandle, account: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        state.core.delete_key(&account)?;
        refresh_tts(&state.core, &state.tts);
        let _ = app.emit("core-event", CoreEvent::ConfigChanged);
        Ok(())
    })
    .await
    .map_err(|e| format!("删除密钥失败：{e}"))?
}

#[tauri::command]
pub async fn test_provider(state: State<'_, AppState>, provider: String, base_url: String, model: String, key: Option<String>, extra_headers: BTreeMap<String, String>, protocol: Option<String>) -> Result<String, String> {
    state.core.test_provider(&provider, &base_url, &model, key.as_deref(), extra_headers, protocol.as_deref()).await
}

#[tauri::command]
pub async fn list_models(state: State<'_, AppState>, provider: String, base_url: String, key: Option<String>, protocol: Option<String>) -> Result<(Vec<ModelInfo>, Option<String>), String> {
    let (list, warning) = state.core.fetch_models(&provider, &base_url, key.as_deref(), protocol.as_deref()).await;
    Ok((list, warning))
}

/// Tauri 的同步命令运行在主线程上，不在 tokio 运行时上下文里；而内核中提交任务、开始聆听、语音播报、
/// 实时模式都会调用 `tokio::spawn`。没有运行时上下文时 `tokio::spawn` 会直接 panic（release 构建下
/// 表现为主线程 abort、应用闪退）。所有可能触达这些入口的同步命令都通过它进入 Tauri 的 tokio 运行时。
pub(crate) fn in_runtime<T>(f: impl FnOnce() -> T) -> T {
    let _guard = tauri::async_runtime::handle().inner().enter();
    f()
}

#[tauri::command]
pub async fn submit_task(app: AppHandle, text: String, source: Option<String>) -> Result<Task, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        in_runtime(|| state.core.submit_task(&text, source.as_deref().unwrap_or("text")))
    })
    .await
    .map_err(|e| format!("提交任务失败：{e}"))?
}

#[tauri::command]
pub fn stop_task(state: State<'_, AppState>) {
    state.core.stop_task();
    state.tts.stop();
}

#[tauri::command]
pub fn set_mode(state: State<'_, AppState>, mode: Mode) -> Result<(), String> {
    state.core.set_mode(mode)
}

#[tauri::command]
pub fn confirm_reply(state: State<'_, AppState>, id: String, approved: bool, reason: Option<String>) -> bool {
    state.core.confirm(&id, approved, reason.as_deref())
}

#[tauri::command]
pub fn pending_confirm(state: State<'_, AppState>) -> Option<ConfirmRequest> {
    state.pending_confirm.lock().unwrap().clone()
}

/// 把悬浮层里可见的提示卡矩形（窗口内 CSS 像素）换算成全局逻辑坐标，供后台轮询判断鼠标是否在提示上。
/// 悬浮层默认整窗鼠标穿透；只有光标移进这些矩形时才临时关闭穿透，让「关闭」按钮可以点击。
#[tauri::command]
pub fn set_overlay_hit_rects(app: AppHandle, rects: Vec<[f64; 4]>) -> Result<(), String> {
    let Some(win) = app.get_webview_window("overlay") else { return Ok(()); };
    let scale = win.scale_factor().unwrap_or(1.0);
    let (ox, oy) = match win.outer_position() {
        Ok(p) => (p.x as f64 / scale, p.y as f64 / scale),
        Err(_) => (0.0, 0.0),
    };
    let global = viewport_rects_to_global(&rects, ox, oy);
    let empty = global.is_empty();
    *crate::OVERLAY_HIT_RECTS.lock().unwrap() = global;
    if empty {
        let _ = win.set_ignore_cursor_events(true);
    }
    Ok(())
}

pub(crate) fn viewport_rects_to_global(rects: &[[f64; 4]], ox: f64, oy: f64) -> Vec<[f64; 4]> {
    rects.iter().map(|r| [ox + r[0], oy + r[1], r[2], r[3]]).collect()
}

pub(crate) fn point_in_any(rects: &[[f64; 4]], x: f64, y: f64) -> bool {
    rects.iter().any(|r| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3])
}

#[tauri::command]
pub async fn start_talk(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        in_runtime(|| state.core.start_talk())
    })
    .await
    .map_err(|e| format!("开始聆听失败：{e}"))?
}

#[tauri::command]
pub fn stop_talk(state: State<'_, AppState>) {
    state.core.stop_talk();
}

#[tauri::command]
pub fn stop_speaking(state: State<'_, AppState>) {
    state.tts.stop();
}

#[tauri::command]
pub async fn tts_preview(app: AppHandle, text: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let cfg = state.core.config();
        if cfg.tts.engine == TtsEngineKind::Off {
            return Err("请先在「语音」里选择播报方式（Edge-TTS、macOS 自带或可配置 API），再试听。".into());
        }
        let key = resolve_secret(state.core.secrets().as_ref(), &cfg.tts.key_account());
        let engine = qingluo_core::voice::tts::build_tts(&cfg.tts, key)?;
        state.tts.set_engine(engine);
        in_runtime(|| state.tts.speak(&text));
        Ok(())
    })
    .await
    .map_err(|e| format!("试听失败：{e}"))?
}

#[tauri::command]
pub async fn start_live(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        in_runtime(|| state.core.start_live())
    })
    .await
    .map_err(|e| format!("开始实时对话失败：{e}"))?
}

#[tauri::command]
pub fn stop_live(state: State<'_, AppState>) {
    state.core.stop_live();
}

#[tauri::command]
pub fn list_tasks(state: State<'_, AppState>, query: Option<String>) -> Vec<Task> {
    state.core.store().list_tasks(query.as_deref())
}

#[tauri::command]
pub fn get_task(state: State<'_, AppState>, id: String) -> Option<Task> {
    state.core.store().get_task(&id)
}

#[tauri::command]
pub fn delete_task(state: State<'_, AppState>, id: String) -> Result<(), String> {
    if let Some(active) = state.core.active_task_snapshot() {
        if active.id == id {
            return Err("这个任务正在执行，请先停止再删除。".into());
        }
    }
    state.core.store().delete_task(&id)
}

#[tauri::command]
pub fn save_routine_from_task(state: State<'_, AppState>, task_id: String, name: String) -> Result<Routine, String> {
    qingluo_core::routines::save_routine_from_task(&state.core, &task_id, &name)
}

#[tauri::command]
pub fn list_routines(state: State<'_, AppState>) -> Vec<Routine> {
    state.core.store().list_routines()
}

#[tauri::command]
pub fn update_routine(state: State<'_, AppState>, mut routine: Routine) -> Result<Routine, String> {
    let name = routine.name.trim().to_string();
    if name.is_empty() { return Err("请为例程起一个名字。".into()); }
    if name.chars().count() > 20 { return Err("例程名称最多 20 个字。".into()); }
    routine.name = name;
    routine.updated_at = chrono::Utc::now().timestamp_millis();
    state.core.store().upsert_routine(&routine)?;
    Ok(routine)
}

#[tauri::command]
pub fn delete_routine(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.core.store().delete_routine(&id)
}

#[tauri::command]
pub fn run_routine(state: State<'_, AppState>, id: String) -> Result<Task, String> {
    let routine = state.core.store().get_routine(&id).ok_or_else(|| "找不到这个例程。".to_string())?;
    if !routine.enabled { return Err("这个例程已停用，请先在例程页启用它。".into()); }
    in_runtime(|| state.core.submit_task(&format!("运行例程 {}", routine.name), "routine"))
}

#[tauri::command]
pub fn list_app_notes(state: State<'_, AppState>) -> Vec<AppNote> {
    state.core.store().list_notes()
}

#[tauri::command]
pub fn add_app_note(state: State<'_, AppState>, app_key: String, app_name: String, content: String) -> Result<AppNote, String> {
    state.core.store().add_note(&app_key, &app_name, &content)
}

#[tauri::command]
pub fn delete_app_note(state: State<'_, AppState>, app_key: String, content: String) -> Result<(), String> {
    state.core.store().delete_note(&app_key, &content)
}

#[tauri::command]
pub fn list_memories(state: State<'_, AppState>) -> Vec<MemoryItem> {
    state.core.store().list_memories()
}

#[tauri::command]
pub fn add_memory(state: State<'_, AppState>, content: String) -> Result<MemoryItem, String> {
    state.core.store().add_memory(&content, chrono::Utc::now().timestamp_millis())
}

#[tauri::command]
pub fn delete_memory(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    state.core.store().delete_memory(id)
}

#[tauri::command]
pub fn list_targets(state: State<'_, AppState>) -> Vec<AppTarget> {
    state.core.platform().list_targets().unwrap_or_default()
}

#[tauri::command]
pub fn permissions(state: State<'_, AppState>) -> Permissions {
    state.core.platform().permissions()
}

#[tauri::command]
pub async fn open_permission(state: State<'_, AppState>, kind: PermissionKind) -> Result<Permissions, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || {
        core.platform().request_permission(kind).map_err(|e| e.to_string())?;
        Ok(core.platform().permissions())
    })
    .await
    .map_err(|e| format!("请求权限失败：{e}"))?
}

#[tauri::command]
pub fn accept_disclosure(state: State<'_, AppState>) -> Result<AppConfig, String> {
    let mut cfg = state.core.config();
    cfg.disclosure_accepted_at = Some(chrono::Utc::now().timestamp_millis());
    state.core.set_config(cfg)
}

#[tauri::command]
pub fn complete_onboarding(state: State<'_, AppState>) -> Result<AppConfig, String> {
    let mut cfg = state.core.config();
    cfg.onboarding_done = true;
    cfg.first_run = false;
    state.core.set_config(cfg)
}

#[tauri::command]
pub async fn export_data(state: State<'_, AppState>, path: Option<String>) -> Result<qingluo_core::export::ExportSummary, String> {
    let out = match path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => {
            let dir = state.data_dir.join("exports");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            dir.join(format!("qingluo-export-{}.zip", chrono::Local::now().format("%Y%m%d-%H%M%S")))
        }
    };
    qingluo_core::export::export_zip(&state.core, &out)
}

#[tauri::command]
pub async fn delete_all_data(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.core.stop_task();
    state.core.stop_live();
    state.core.discard_talk();
    state.tts.stop();
    if let Err(e) = qingluo_core::export::delete_all_data(&state.core) {
        return Err(e);
    }
    // The database rows, config file, logs, models and keychain entries are gone; reset in-memory state.
    let _ = state.core.set_config(AppConfig::default());
    *state.pending_confirm.lock().unwrap() = None;
    refresh_tts(&state.core, &state.tts);
    let _ = app.emit("core-event", CoreEvent::ConfigChanged);
    Ok(())
}

#[tauri::command]
pub async fn check_update(state: State<'_, AppState>, url: Option<String>) -> Result<qingluo_core::update::UpdateCheck, String> {
    let current = env!("CARGO_PKG_VERSION");
    let url = url.unwrap_or_else(|| state.core.config().update_url).trim().to_string();
    if url.is_empty() {
        return Ok(qingluo_core::update::UpdateCheck {
            available: false,
            current: current.to_string(),
            latest: current.to_string(),
            notes: "当前已是最新开发版（尚未配置更新地址）。".into(),
            url: None,
            sha256: None,
        });
    }
    qingluo_core::update::check(&url, current).await
}

#[tauri::command]
pub fn control_info(state: State<'_, AppState>) -> Option<qingluo_core::control::ControlInfo> {
    state.core.control_info()
}


#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceCatalog {
    edge: Vec<qingluo_core::voice::edge_tts::EdgeVoice>,
    system: Vec<qingluo_core::voice::tts::SystemVoice>,
}

#[tauri::command]
pub fn voice_catalog() -> VoiceCatalog {
    VoiceCatalog {
        edge: qingluo_core::voice::edge_tts::edge_voices(),
        system: qingluo_core::voice::tts::list_system_voices(),
    }
}

#[tauri::command]
pub fn speech_models(state: State<'_, AppState>) -> Vec<qingluo_core::voice::models::SpeechModelStatus> {
    qingluo_core::voice::models::list(&state.data_dir)
}

#[tauri::command]
pub async fn install_speech_model(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<qingluo_core::voice::models::SpeechModelStatus, String> {
    let dir = state.data_dir.clone();
    let app2 = app.clone();
    let id_for_cb = id.clone();
    qingluo_core::voice::models::install(&dir, &id, move |done, total| {
        let _ = app2.emit("speech-model-progress", serde_json::json!({"id": id_for_cb, "downloaded": done, "total": total}));
    })
    .await?;
    qingluo_core::voice::models::list(&dir).into_iter().find(|m| m.id == id).ok_or_else(|| "模型安装后没有找到文件".to_string())
}

#[tauri::command]
pub fn remove_speech_model(state: State<'_, AppState>, id: String) -> Result<(), String> {
    qingluo_core::voice::models::remove(&state.data_dir, &id)
}

#[tauri::command]
pub fn curated(provider: String) -> Vec<ModelInfo> {
    curated_models(&provider)
}

#[tauri::command]
pub fn presets() -> Vec<serde_json::Value> {
    presets_view()
}

#[tauri::command]
pub fn preset_detail(provider: String) -> Option<serde_json::Value> {
    preset_by_id(&provider).map(qingluo_core::providers::preset_to_json)
}

#[tauri::command]
pub fn state_dump(state: State<'_, AppState>) -> serde_json::Value {
    let b = build_bootstrap(&state);
    serde_json::to_value(b).unwrap_or(serde_json::Value::Null)
}

#[allow(dead_code)]
fn _keep_manager_import(app: &AppHandle) -> Option<tauri::WebviewWindow> { app.get_webview_window("main") }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_runtime_allows_tokio_spawn_from_a_plain_thread() {
        // Tauri 同步命令运行在主线程上，这里模拟“当前线程不在 tokio 运行时里”的情况。
        let handle = in_runtime(|| tokio::spawn(async { 40 + 2 }));
        let value = tauri::async_runtime::block_on(handle).expect("spawned task should complete");
        assert_eq!(value, 42);
    }

    #[test]
    fn overlay_hit_rects_convert_to_global_and_test_edges_correctly() {
        let global = viewport_rects_to_global(&[[10.0, 20.0, 100.0, 40.0]], 5.0, -7.0);
        assert_eq!(global, vec![[15.0, 13.0, 100.0, 40.0]]);
        assert!(point_in_any(&global, 15.0, 13.0));
        assert!(point_in_any(&global, 114.9, 52.9));
        // 右边界和下边界不算命中（避免贴边误判）
        assert!(!point_in_any(&global, 115.0, 53.0));
        assert!(!point_in_any(&global, 14.0, 20.0));
        assert!(!point_in_any(&[], 15.0, 13.0));
    }

    #[test]
    fn raw_tokio_spawn_panics_outside_a_runtime() {
        // 记录回归原因：没有运行时上下文时直接 tokio::spawn 会 panic（release 构建下导致闪退）。
        let result = std::panic::catch_unwind(|| {
            let _ = tokio::spawn(async {});
        });
        assert!(result.is_err(), "tokio::spawn outside a runtime is expected to panic");
    }
}
