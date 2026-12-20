//! 轻落（Qingluo）命令行：与正在运行的桌面应用通信（本机控制服务），或离线独立运行内核。

use anyhow::{anyhow, bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use futures_util::StreamExt;
use qingluo_core::config::{AppConfig, KEYRING_SERVICE};
use qingluo_core::core::{CoreDeps, CoreInner};
use qingluo_core::secrets::{resolve_secret, KeyringStore};
use qingluo_core::types::*;
use qingluo_core::voice;
use qingluo_platform::Platform;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Parser)]
#[command(name = "qingluo", version, about = "轻落（Qingluo）命令行工具：让电脑听懂中文指令")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// 让轻落完成一个中文任务（默认只预演；连接桌面应用时由应用执行）
    Run(RunArgs),
    /// 检查系统权限、模型服务、语音与钥匙串配置
    Doctor {
        #[arg(long)]
        json: bool,
    },
    /// 列出可选模型（优先向服务商拉取，失败时显示内置清单）
    Models {
        /// 服务商 ID，例如 bailian、deepseek、volcengine
        provider: Option<String>,
        #[arg(long)]
        base_url: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// 管理应用专属笔记
    Notes {
        #[command(subcommand)]
        cmd: NotesCmd,
    },
    /// 管理本机离线语音模型
    SpeechModel {
        #[command(subcommand)]
        cmd: SpeechCmd,
    },
    /// 启动 MCP 服务器（默认 stdio；--http 时监听本机 HTTP）
    Mcp(McpArgs),
    /// 回放任务的六段计时日志（任务 ID 或 latest）
    Replay {
        task: String,
        /// 指定日志文件或目录（默认使用数据目录下的 logs/runs）
        #[arg(long)]
        log: Option<PathBuf>,
    },
    /// 用离线演示模型做一次基准：测量采集与端到端耗时
    Bench {
        #[arg(long, default_value_t = 3)]
        runs: u32,
        #[arg(long)]
        json: bool,
    },
    /// 导出本地数据为 zip（数据库、配置、日志；永远不包含 API Key）
    Export {
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

#[derive(Args)]
struct RunArgs {
    /// 任务描述（简体中文）
    #[arg(required = true)]
    task: Vec<String>,
    /// 强制使用某个服务商；demo 表示离线演示模型
    #[arg(long)]
    provider: Option<String>,
    /// 本次运行模式：dry-run（预演）/ background（后台）/ drive（接管）/ guide（教学）
    #[arg(long)]
    mode: Option<String>,
    /// 允许按当前配置真实操作电脑（默认只预演）
    #[arg(long)]
    live: bool,
    /// 使用离线演示平台：不读取也不操作真实电脑，仅用于体验和测试
    #[arg(long)]
    demo_platform: bool,
    /// 不连接桌面应用，直接在本进程运行内核
    #[arg(long)]
    standalone: bool,
    /// 遇到确认提示时自动同意（仅在 --live 时生效）
    #[arg(long)]
    yes: bool,
    #[arg(long)]
    json: bool,
    /// 最长等待秒数
    #[arg(long, default_value_t = 90)]
    timeout: u64,
}

#[derive(Subcommand)]
enum NotesCmd {
    /// 列出全部应用笔记
    List,
    /// 添加一条笔记（每个应用最多 5 条，最多 10 个应用）
    Add { app: String, content: String },
    /// 删除一条笔记
    Delete { app: String, content: String },
}

#[derive(Subcommand)]
enum SpeechCmd {
    /// 列出本机语音模型及安装状态
    List,
    /// 从 hf-mirror 下载并校验模型（whisper:base 或 whisper:small）
    Install { id: String },
    /// 删除已下载的模型
    Remove { id: String },
}

#[derive(Args)]
struct McpArgs {
    /// 以本机 HTTP 模式监听端口（POST /mcp，需 Bearer 令牌）
    #[arg(long)]
    http: Option<u16>,
    /// 独立运行时使用的服务商（demo 为离线演示模型）
    #[arg(long)]
    provider: Option<String>,
    /// 使用离线演示平台（不读取也不操作真实电脑）
    #[arg(long)]
    demo_platform: bool,
}

fn data_dir() -> PathBuf {
    std::env::var_os("QINGLUO_DATA_DIR").map(PathBuf::from).unwrap_or_else(AppConfig::data_dir)
}

fn parse_mode(s: &str) -> Result<Mode> {
    match s.trim().to_ascii_lowercase().as_str() {
        "dry-run" | "dryrun" | "dry" | "预演" => Ok(Mode::DryRun),
        "background" | "bg" | "后台" => Ok(Mode::Background),
        "drive" | "接管" => Ok(Mode::Drive),
        "guide" | "教学" => Ok(Mode::Guide),
        other => bail!("未知模式：{other}（可选 dry-run / background / drive / guide）"),
    }
}

fn mode_str(m: Mode) -> &'static str {
    match m {
        Mode::DryRun => "dry-run",
        Mode::Background => "background",
        Mode::Drive => "drive",
        Mode::Guide => "guide",
    }
}

/// Builds an in-process core. `force_dry_run` pins the mode to DryRun so nothing can touch the PC.
async fn build_core(demo_platform: bool, provider_override: Option<&str>, force_dry_run: bool) -> Result<Arc<CoreInner>, String> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建数据目录 {}：{e}", dir.display()))?;
    let config_path = dir.join("config.json");
    let mut cfg = AppConfig::load_or_default(&config_path);
    if let Some(p) = provider_override {
        if p == "demo" {
            cfg.planner.provider = "demo".into();
            cfg.planner.base_url.clear();
            cfg.planner.model = "demo:scripted".into();
        } else if let Some(preset) = qingluo_core::providers::preset_by_id(p) {
            let provider_changed = cfg.planner.provider != p;
            cfg.planner.provider = p.into();
            if provider_changed || cfg.planner.base_url.trim().is_empty() { cfg.planner.base_url = preset.base_url.to_string(); }
            if provider_changed && qingluo_core::providers::preset_by_id(&cfg.planner.provider).is_none() {
                cfg.planner.model = qingluo_core::providers::curated_models(p).first().map(|m| m.id.clone()).unwrap_or_default();
            }
        } else {
            return Err(format!("未知的服务商：{p}"));
        }
    }
    if force_dry_run { cfg.mode = Mode::DryRun; }
    let platform: Arc<dyn Platform> = if demo_platform {
        Arc::new(qingluo_platform::demo::demo_platform())
    } else {
        qingluo_platform::create_native_platform().map_err(|e| e.to_string())?
    };
    let store = Arc::new(qingluo_core::store::Store::open(&dir.join("qingluo.db"))?);
    let secrets = Arc::new(KeyringStore::new(KEYRING_SERVICE));
    let deps = CoreDeps { config: cfg, config_path, store, secrets, platform, data_dir: dir.clone(), backend_override: None };
    CoreInner::new(deps)
}

fn print_event(ev: &CoreEvent) {
    match ev {
        CoreEvent::StepAdded { step, .. } | CoreEvent::StepUpdated { step, .. } => {
            let mark = match step.status {
                StepStatus::Running => "…",
                StepStatus::Done => "✓",
                StepStatus::Failed => "✗",
                StepStatus::Cancelled => "⊘",
                StepStatus::Skipped => "-",
                StepStatus::Pending => "·",
            };
            let detail = step.detail.as_deref().filter(|d| !d.is_empty()).map(|d| format!(" — {}", truncate(d, 80))).unwrap_or_default();
            println!("  {mark} {}", truncate(&step.text, 120));
            if !detail.is_empty() && matches!(step.kind, StepKind::Command | StepKind::Confirm | StepKind::Answer | StepKind::Say) { println!("     {detail}"); }
        }
        CoreEvent::CommandParsed { line, .. } => println!("  ▸ {line}"),
        CoreEvent::ConfirmRequest { request } => println!("  ⚠ 需要确认：{}（{}）", request.title, request.detail),
        CoreEvent::ConfirmResolved { approved, reason, .. } => println!("  {} {}", if *approved { "已同意：" } else { "已取消：" }, reason),
        CoreEvent::Say { text, .. } | CoreEvent::Answer { text, .. } => println!("  💬 {text}"),
        CoreEvent::Notice { level, message } => eprintln!("  [{level}] {message}"),
        CoreEvent::Transcript { text, partial, .. } => println!("  🎙 {}{}", text, if *partial { " …" } else { "" }),
        CoreEvent::TaskFinished { status, summary, .. } => println!("  {}（{}）{}", status.label(), status_str(*status), if summary.is_empty() { String::new() } else { format!("：{summary}") }),
        _ => {}
    }
}

fn status_str(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::Pending => "pending",
        TaskStatus::Running => "running",
        TaskStatus::WaitingConfirm => "waiting-confirm",
        TaskStatus::Done => "done",
        TaskStatus::Stopped => "stopped",
        TaskStatus::Failed => "failed",
    }
}

fn truncate(s: &str, max: usize) -> String {
    let one = s.replace('\n', " ");
    if one.chars().count() <= max { one } else { format!("{}…", one.chars().take(max).collect::<String>()) }
}

fn print_task(t: &Task) {
    println!("任务 {}：{}", t.id, t.title);
    println!("  模式：{}  来源：{}  状态：{}", mode_str(t.mode), t.source, t.status.label());
    if let Some(app) = &t.target_app { println!("  目标应用：{app}"); }
    for s in &t.steps {
        let mark = match s.status { StepStatus::Done => "✓", StepStatus::Failed => "✗", StepStatus::Cancelled => "⊘", StepStatus::Skipped => "-", StepStatus::Running => "…", StepStatus::Pending => "·" };
        println!("  {mark} {:?} {}", s.kind, truncate(&s.text, 140));
    }
    if let Some(sum) = &t.summary { if !sum.is_empty() { println!("  结果：{sum}"); } }
    if let Some(ms) = t.duration_ms { println!("  耗时：{ms} 毫秒"); }
}

// ---------- control service client ----------

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ControlFile {
    port: u16,
    token: String,
    #[allow(dead_code)]
    pid: u32,
    #[serde(default)]
    url: String,
}

impl ControlFile {
    fn base(&self) -> String {
        if self.url.is_empty() { format!("http://127.0.0.1:{}", self.port) } else { self.url.trim_end_matches('/').to_string() }
    }
}

async fn live_control() -> Option<ControlFile> {
    let path = data_dir().join("control.json");
    let text = std::fs::read_to_string(path).ok()?;
    let info: ControlFile = serde_json::from_str(&text).ok()?;
    let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_millis(800)).build().ok()?;
    match client.get(format!("{}/health", info.base())).send().await {
        Ok(r) if r.status().is_success() => {
            let v: Value = r.json().await.unwrap_or(Value::Null);
            if v["app"] == "qingluo" { Some(info) } else { None }
        }
        _ => None,
    }
}

async fn rpc(info: &ControlFile, method: &str, params: Value) -> Result<Value> {
    let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(30)).build()?;
    let resp = client.post(format!("{}/rpc", info.base())).bearer_auth(&info.token).json(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})).send().await.with_context(|| "无法连接轻落本机控制服务")?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        bail!("控制服务返回 HTTP {}：{}", status.as_u16(), v["error"]["message"].as_str().or_else(|| v["message"].as_str()).unwrap_or("未知错误"));
    }
    if !v["error"].is_null() && v.get("error").is_some() {
        bail!("{}", v["error"]["message"].as_str().unwrap_or("未知错误"));
    }
    Ok(v["result"].clone())
}

async fn run_via_app(info: ControlFile, text: &str, args: &RunArgs) -> Result<()> {
    let mode = if let Some(m) = &args.mode { Some(parse_mode(m)?) } else if args.live { None } else { Some(Mode::DryRun) };
    let mut params = json!({"text": text, "source": "cli"});
    if let Some(m) = mode { params["mode"] = json!(mode_str(m)); }
    let task = rpc(&info, "run_task", params).await?;
    let id = task["id"].as_str().unwrap_or("").to_string();
    if id.is_empty() { bail!("控制服务没有返回任务 ID"); }
    println!("已交给正在运行的轻落应用：任务 {id}（{}）", task["title"].as_str().unwrap_or(""));
    // Subscribe to events before waiting.
    let ws_url = format!("{}/events?token={}", info.base().replace("http://", "ws://"), info.token);
    let (mut ws, _) = tokio::time::timeout(Duration::from_secs(5), tokio_tungstenite::connect_async(&ws_url)).await.map_err(|_| anyhow!("连接事件流超时"))?.map_err(|e| anyhow!("连接事件流失败：{e}"))?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(args.timeout);
    let mut finished: Option<(TaskStatus, String)> = None;
    loop {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        if left.is_zero() {
            println!("等待超时，任务仍在后台运行。稍后可用 qingluo replay {id} 查看计时日志，或在主窗口查看结果。");
            break;
        }
        match tokio::time::timeout(left, ws.next()).await {
            Err(_) => continue,
            Ok(None) => { eprintln!("事件流已断开。"); break; }
            Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Text(t)))) => {
                let Ok(ev) = serde_json::from_str::<CoreEvent>(&t) else { continue; };
                match &ev {
                    CoreEvent::StepAdded { task_id, .. } | CoreEvent::StepUpdated { task_id, .. } if task_id != &id => continue,
                    CoreEvent::TaskFinished { task_id, .. } if task_id != &id => continue,
                    _ => {}
                }
                print_event(&ev);
                match ev {
                    CoreEvent::ConfirmRequest { request } => {
                        if args.yes && args.live {
                            let _ = rpc(&info, "confirm", json!({"id": request.id, "approved": true, "reason": "命令行 --yes 自动同意"})).await;
                        } else if !args.live {
                            println!("  （当前是预演任务，不会真正执行。如需自动同意确认，请加 --live --yes）");
                        } else {
                            println!("  请在桌面应用的确认胶囊里点击「确认」或「取消」。");
                        }
                    }
                    CoreEvent::TaskFinished { status, summary, .. } => { finished = Some((status, summary)); break; }
                    _ => {}
                }
            }
            Ok(Some(Ok(_))) => continue,
            Ok(Some(Err(e))) => return Err(anyhow!("事件流中断：{e}")),
        }
    }
    let task_v = rpc(&info, "task_status", json!({"id": id})).await.unwrap_or(Value::Null);
    if let Ok(task) = serde_json::from_value::<Task>(task_v) {
        if args.json { println!("{}", serde_json::to_string_pretty(&task)?); } else { println!(); print_task(&task); }
        if let Some((status, _)) = finished { if status != TaskStatus::Done { std::process::exit(1); } }
    } else if let Some((status, _)) = finished {
        if status != TaskStatus::Done { std::process::exit(1); }
    }
    Ok(())
}

async fn run_standalone(text: &str, args: &RunArgs) -> Result<()> {
    let mode = if let Some(m) = &args.mode { Some(parse_mode(m)?) } else if args.live { None } else { Some(Mode::DryRun) };
    let core = build_core(args.demo_platform, args.provider.as_deref(), false).await.map_err(|e| anyhow!(e))?;
    if args.live && !args.demo_platform {
        eprintln!("提示：--live 会按轻落当前配置的模式真实操作电脑（涉及发送/删除/支付/凭据时仍需确认）。");
    }
    if let (Some(Mode::Drive), false) = (mode, core.config().drive_allowed) {
        bail!("接管模式尚未授权：请先在轻落里打开「设置 → 安全」，把「允许接管模式」开关打开（弹窗里点「我了解，允许」），再用 drive 模式。");
    }
    let mut rx = core.subscribe();
    let task = core.submit_task_with_mode(text, "cli", mode).map_err(|e| anyhow!(e))?;
    println!("任务 {}：{}（{}）", task.id, task.title, mode_str(task.mode));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(args.timeout);
    let mut finished: Option<(TaskStatus, String)> = None;
    loop {
        match tokio::time::timeout_at(deadline, rx.recv()).await {
            Err(_) => { println!("等待超时，已停止任务。"); core.stop_task(); break; }
            Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
            Ok(Err(_)) => break,
            Ok(Ok(ev)) => {
                match &ev {
                    CoreEvent::StepAdded { task_id, .. } | CoreEvent::StepUpdated { task_id, .. } if task_id != &task.id => continue,
                    CoreEvent::TaskFinished { task_id, .. } if task_id != &task.id => continue,
                    _ => {}
                }
                print_event(&ev);
                match ev {
                    CoreEvent::ConfirmRequest { request } => {
                        if args.yes {
                            let _ = core.confirm(&request.id, true, Some("命令行 --yes 自动同意"));
                        } else {
                            eprintln!("  需要你确认：{}（{}）", request.title, request.detail);
                            eprintln!("  当前是非交互命令行，已默认取消这一步；如确需自动同意，请加 --yes（配合 --live）。");
                            let _ = core.confirm(&request.id, false, Some("命令行未授权"));
                        }
                    }
                    CoreEvent::TaskFinished { status, summary, .. } => { finished = Some((status, summary)); break; }
                    _ => {}
                }
            }
        }
    }
    let final_task = core.store().get_task(&task.id);
    if let Some(t) = &final_task {
        if args.json { println!("{}", serde_json::to_string_pretty(t)?); } else { println!(); print_task(t); }
    }
    if let Some((status, _)) = finished { if status != TaskStatus::Done { std::process::exit(1); } }
    Ok(())
}

async fn cmd_run(args: RunArgs) -> Result<()> {
    let text = args.task.join(" ");
    if text.trim().is_empty() { bail!("请提供任务描述，例如：qingluo run \"往下滚一屏\""); }
    if !args.standalone && args.provider.is_none() && !args.demo_platform {
        if let Some(info) = live_control().await {
            return run_via_app(info, text.trim(), &args).await;
        }
    }
    run_standalone(text.trim(), &args).await
}

async fn cmd_doctor(json_out: bool) -> Result<()> {
    let dir = data_dir();
    let cfg_path = dir.join("config.json");
    let cfg_exists = cfg_path.exists();
    let cfg = AppConfig::load_or_default(&cfg_path);
    let secrets = KeyringStore::new(KEYRING_SERVICE);
    let platform = qingluo_platform::create_native_platform().ok();
    let perms = platform.as_ref().map(|p| p.permissions());
    let control = live_control().await;
    let has_key = |acct: &str| resolve_secret(&secrets, acct).is_some();
    let provider_name = qingluo_core::providers::preset_by_id(&cfg.planner.provider).map(|p| p.name.to_string()).unwrap_or_else(|| cfg.planner.provider.clone());
    let stt_apple = matches!(cfg.stt.engine, qingluo_core::config::SttEngine::Apple);
    let models = voice::models::list(&dir);
    let report = json!({
        "app": "qingluo",
        "version": env!("CARGO_PKG_VERSION"),
        "os": if cfg!(target_os = "windows") { "windows" } else { "macos" },
        "dataDir": dir.to_string_lossy(),
        "configExists": cfg_exists,
        "controlService": control.as_ref().map(|c| json!({"running": true, "port": c.port})).unwrap_or(json!({"running": false})),
        "permissions": perms.as_ref().map(|p| json!({"screen": p.screen, "accessibility": p.accessibility, "inputMonitoring": p.input_monitoring, "microphone": p.microphone})).unwrap_or(json!({"available": false})),
        "planner": {
            "provider": cfg.planner.provider,
            "providerName": provider_name,
            "model": cfg.planner.model,
            "baseUrl": cfg.planner.base_url,
            "hasKey": has_key(&cfg.planner.key_account()),
            "mode": mode_str(cfg.mode),
            "vision": cfg.planner.vision_override.unwrap_or_else(|| qingluo_core::providers::vision_for(&cfg.planner.provider, &cfg.planner.model)),
        },
        "stt": {
            "engine": format!("{:?}", cfg.stt.engine).to_lowercase(),
            "model": cfg.stt.model,
            "hasKey": has_key(&cfg.stt.key_account()),
            "appleSpeech": stt_apple,
            "localModels": models.iter().map(|m| json!({"id": m.id, "installed": m.installed})).collect::<Vec<_>>(),
        },
        "tts": {"engine": format!("{:?}", cfg.tts.engine).to_lowercase(), "enabled": cfg.tts.enabled},
        "live": {"available": cfg.disclosure_accepted_at.is_some()},
        "shortcut": cfg.shortcut,
    });
    if json_out {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    let yes = |b: bool| if b { "已授权" } else { "未授权" };
    let has = |b: bool| if b { "已保存" } else { "未填写" };
    println!("轻落 · 环境诊断（版本 {}）", env!("CARGO_PKG_VERSION"));
    println!("\n[数据]");
    println!("  数据目录：{}", dir.display());
    println!("  配置文件：{}", if cfg_exists { "存在" } else { "尚未创建（首次启动应用或运行时自动生成）" });
    println!("  本机控制服务：{}", match &control { Some(c) => format!("运行中（127.0.0.1:{}）", c.port), None => "未运行（桌面应用未启动）".into() });
    println!("\n[系统权限]");
    match &perms {
        Some(p) => {
            println!("  屏幕录制：{}", yes(p.screen));
            println!("  辅助功能：{}", yes(p.accessibility));
            println!("  输入监控：{}", yes(p.input_monitoring));
            println!("  麦克风：{}", yes(p.microphone));
            for n in &p.notes { println!("  说明：{n}"); }
            if !(p.screen && p.accessibility) { println!("  提示：到「系统设置 → 隐私与安全性」授权后重新启动轻落；或在应用内「设置 → 隐私」一键打开。"); }
        }
        None => println!("  无法读取系统权限（当前系统不受支持）"),
    }
    println!("\n[模型与语音]");
    println!("  规划模型：{}（{} · {}）  API Key：{}", provider_name, cfg.planner.provider, if cfg.planner.model.is_empty() { "未选择" } else { &cfg.planner.model }, has(has_key(&cfg.planner.key_account())));
    println!("  接口地址：{}", if cfg.planner.base_url.is_empty() { "（未填写）" } else { &cfg.planner.base_url });
    println!("  当前模式：{}  快捷键：{}", mode_str(cfg.mode), cfg.shortcut);
    if stt_apple {
        println!("  语音识别：macOS 自带（Apple Speech，无需 API Key）");
    } else {
        println!("  语音识别：云端 API · {}  API Key：{}", cfg.stt.model, has(has_key(&cfg.stt.key_account())));
    }
    let tts_label = match cfg.tts.engine {
        qingluo_core::config::TtsEngine::Edge => format!("Edge-TTS · {}", if cfg.tts.edge_voice.is_empty() { "zh-CN-XiaoxiaoNeural" } else { &cfg.tts.edge_voice }),
        qingluo_core::config::TtsEngine::Mac => "macOS 自带语音".to_string(),
        qingluo_core::config::TtsEngine::Cloud => format!("可配置 API · {}", cfg.tts.model),
        qingluo_core::config::TtsEngine::Off => "关闭播报".to_string(),
    };
    println!("  语音播报：{}（{}）", tts_label, if cfg.tts.enabled { "已开启" } else { "关闭" });
    println!("  实时模式：本地语音对话（{}）", if cfg.disclosure_accepted_at.is_some() { "已同意数据披露" } else { "尚未同意数据披露" });
    Ok(())
}

async fn cmd_models(provider: Option<String>, base_url: Option<String>, json_out: bool) -> Result<()> {
    let dir = data_dir();
    let cfg = AppConfig::load_or_default(&dir.join("config.json"));
    let provider = provider.unwrap_or_else(|| cfg.planner.provider.clone());
    let preset = qingluo_core::providers::preset_by_id(&provider);
    if preset.is_none() { bail!("未知的服务商：{provider}。可用：{}", qingluo_core::providers::PRESETS.iter().map(|p| p.id).collect::<Vec<_>>().join("、")); }
    let preset = preset.unwrap();
    let base = base_url.unwrap_or_else(|| if provider == cfg.planner.provider && !cfg.planner.base_url.is_empty() { cfg.planner.base_url.clone() } else { preset.base_url.to_string() });
    let secrets = KeyringStore::new(KEYRING_SERVICE);
    let key = resolve_secret(&secrets, &cfg.planner.key_account());
    let mut source = "内置清单";
    let mut models: Vec<qingluo_core::providers::ModelInfo> = Vec::new();
    if provider == "demo" {
        models = qingluo_core::providers::curated_models("demo");
    } else if base.trim().is_empty() {
        models = qingluo_core::providers::curated_models(&provider);
    } else {
        let client = qingluo_core::providers::OpenAiCompat::new(&base, key, BTreeMap::new());
        match client.list_models().await {
            Ok(list) if !list.is_empty() => { models = list; source = "服务商实时列表"; }
            Ok(_) => { models = qingluo_core::providers::curated_models(&provider); }
            Err(e) => {
                eprintln!("无法从服务商获取模型列表（{}），已回退到内置清单。", e.0);
                models = qingluo_core::providers::curated_models(&provider);
            }
        }
    }
    if json_out {
        println!("{}", serde_json::to_string_pretty(&json!({"provider": provider, "name": preset.name, "source": source, "models": models}))?);
        return Ok(());
    }
    println!("{}（{}）· 模型来源：{}", preset.name, provider, source);
    for m in &models {
        println!("  {:<40} {}", m.id, if m.vision { "视觉" } else { "纯文本" });
    }
    Ok(())
}

fn cmd_notes(cmd: NotesCmd) -> Result<()> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir)?;
    let store = qingluo_core::store::Store::open(&dir.join("qingluo.db")).map_err(|e| anyhow!(e))?;
    match cmd {
        NotesCmd::List => {
            let notes = store.list_notes();
            if notes.is_empty() { println!("还没有保存任何应用笔记。"); return Ok(()); }
            let mut last = String::new();
            for n in notes {
                if n.app_key != last { println!("{}（{}）", n.app_name, n.app_key); last = n.app_key.clone(); }
                println!("  - {}", n.content);
            }
        }
        NotesCmd::Add { app, content } => {
            let key = app.trim().to_ascii_lowercase();
            let note = store.add_note(&key, app.trim(), &content).map_err(|e| anyhow!(e))?;
            println!("已为「{}」保存笔记：{}", note.app_name, note.content);
        }
        NotesCmd::Delete { app, content } => {
            store.delete_note(app.trim().to_ascii_lowercase().as_str(), content.trim()).map_err(|e| anyhow!(e))?;
            println!("已删除笔记。");
        }
    }
    Ok(())
}

async fn cmd_speech_model(cmd: SpeechCmd) -> Result<()> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir)?;
    match cmd {
        SpeechCmd::List => {
            for m in voice::models::list(&dir) {
                println!("{:<16} {:<26} {:>6} MB  {}", m.id, m.label, m.size_mb, if m.installed { format!("已安装（{} 字节）", m.installed_bytes.unwrap_or(0)) } else { "未安装".into() });
                println!("    {}", m.note);
            }
        }
        SpeechCmd::Install { id } => {
            let preset = voice::models::preset(&id).ok_or_else(|| anyhow!("未知的语音模型：{id}（可选 whisper:base、whisper:small）"))?;
            eprintln!("正在从 hf-mirror 下载 {}（约 {} MB）并校验 SHA-256…", preset.label, preset.size_mb);
            let last = std::sync::atomic::AtomicU64::new(0);
            let path = voice::models::install(&dir, &id, |done, total| {
                let bucket = done / (4 * 1024 * 1024);
                let prev = last.swap(bucket, std::sync::atomic::Ordering::SeqCst);
                if bucket != prev {
                    match total { Some(t) if t > 0 => eprintln!("  已下载 {:.1} / {:.1} MB（{}%）", done as f64 / 1048576.0, t as f64 / 1048576.0, done * 100 / t), _ => eprintln!("  已下载 {:.1} MB", done as f64 / 1048576.0) }
                }
            }).await.map_err(|e| anyhow!(e))?;
            println!("安装完成：{}", path.display());
        }
        SpeechCmd::Remove { id } => {
            voice::models::remove(&dir, &id).map_err(|e| anyhow!(e))?;
            println!("已删除语音模型 {id}。");
        }
    }
    Ok(())
}

async fn cmd_mcp(args: McpArgs) -> Result<()> {
    let core = build_core(args.demo_platform, args.provider.as_deref(), true).await.map_err(|e| anyhow!(e))?;
    match args.http {
        None => {
            eprintln!("轻落 MCP 服务器已在 stdio 启动（仅预演模式，不会操作真实电脑）。");
            qingluo_core::mcp::serve_stdio(core).await;
            Ok(())
        }
        Some(port) => {
            let token = std::env::var("QINGLUO_MCP_TOKEN").ok().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| {
                let mut bytes = [0u8; 24];
                use rand::RngCore;
                rand::thread_rng().fill_bytes(&mut bytes);
                bytes.iter().map(|b| format!("{b:02x}")).collect()
            });
            eprintln!("轻落 MCP HTTP 服务：http://127.0.0.1:{port}/mcp");
            eprintln!("访问令牌（Authorization: Bearer）：{token}");
            qingluo_core::mcp::serve_http(core, port, token).await.map_err(|e| anyhow!(e))
        }
    }
}

fn cmd_replay(task: &str, log: Option<PathBuf>) -> Result<()> {
    let dir = log.unwrap_or_else(|| data_dir().join("logs").join("runs"));
    let path = qingluo_core::clock::resolve_log_path(&dir, Some(task)).ok_or_else(|| anyhow!("找不到任务 {task} 的计时日志（{}）", dir.display()))?;
    let entries = qingluo_core::clock::read_entries(&path);
    println!("日志文件：{}", path.display());
    println!("{}", qingluo_core::clock::render_replay(&entries));
    Ok(())
}

async fn cmd_bench(runs: u32, json_out: bool) -> Result<()> {
    let core = build_core(true, Some("demo"), true).await.map_err(|e| anyhow!(e))?;
    let runs = runs.clamp(1, 50);
    let mut records = Vec::new();
    for i in 0..runs {
        let mut rx = core.subscribe();
        let t0 = Instant::now();
        let task = core.submit_task_with_mode("帮我看看屏幕上有什么", "bench", Some(Mode::DryRun)).map_err(|e| anyhow!(e))?;
        let mut first_event_ms: Option<u128> = None;
        let mut final_status = None;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        loop {
            match tokio::time::timeout_at(deadline, rx.recv()).await {
                Err(_) => { core.stop_task(); break; }
                Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
                Ok(Err(_)) => break,
                Ok(Ok(ev)) => {
                    if first_event_ms.is_none() && matches!(ev, CoreEvent::CommandParsed { .. } | CoreEvent::StepAdded { .. }) { first_event_ms = Some(t0.elapsed().as_millis()); }
                    if let CoreEvent::TaskFinished { task_id, status, .. } = ev { if task_id == task.id { final_status = Some(status); break; } }
                }
            }
        }
        let total_ms = t0.elapsed().as_millis() as u64;
        let stored = core.store().get_task(&task.id);
        let steps = stored.as_ref().map(|t| t.steps.len()).unwrap_or(0);
        let capture_ms = {
            let ts = Instant::now();
            let _ = core.platform().capture(&CaptureRequest { max_edge: core.config().capture_max_edge, jpeg_quality: 70, ..Default::default() });
            ts.elapsed().as_millis() as u64
        };
        records.push(json!({"run": i + 1, "totalMs": total_ms, "firstEventMs": first_event_ms, "captureMs": capture_ms, "steps": steps, "status": final_status.map(status_str)}));
    }
    if json_out {
        println!("{}", serde_json::to_string_pretty(&json!({"provider": "demo", "platform": "demo", "runs": records}))?);
    } else {
        println!("离线演示基准（演示模型 + 演示平台，不触碰真实电脑）");
        println!("{:<4}{:>12}{:>14}{:>12}{:>8}  状态", "轮次", "总耗时(ms)", "首事件(ms)", "采集(ms)", "步骤");
        for r in &records {
            println!("{:<4}{:>12}{:>14}{:>12}{:>8}  {}", r["run"], r["totalMs"], r["firstEventMs"].as_u64().map(|v| v.to_string()).unwrap_or_else(|| "-".into()), r["captureMs"], r["steps"], r["status"].as_str().unwrap_or("-"));
        }
    }
    Ok(())
}

async fn cmd_export(out: Option<PathBuf>) -> Result<()> {
    let core = build_core(true, None, true).await.map_err(|e| anyhow!(e))?;
    let out = out.unwrap_or_else(|| {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        PathBuf::from(format!("qingluo-export-{stamp}.zip"))
    });
    let sum = qingluo_core::export::export_zip(&core, &out).map_err(|e| anyhow!(e))?;
    println!("已导出到：{}（{} 字节，{} 个文件）", sum.path, sum.bytes, sum.files.len());
    for f in &sum.files { println!("  - {f}"); }
    println!("说明：API Key 只保存在系统凭据库中，不会包含在导出文件里。");
    Ok(())
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let res: Result<()> = match cli.cmd {
        Cmd::Run(args) => cmd_run(args).await,
        Cmd::Doctor { json } => cmd_doctor(json).await,
        Cmd::Models { provider, base_url, json } => cmd_models(provider, base_url, json).await,
        Cmd::Notes { cmd } => cmd_notes(cmd),
        Cmd::SpeechModel { cmd } => cmd_speech_model(cmd).await,
        Cmd::Mcp(args) => cmd_mcp(args).await,
        Cmd::Replay { task, log } => cmd_replay(&task, log),
        Cmd::Bench { runs, json } => cmd_bench(runs, json).await,
        Cmd::Export { out } => cmd_export(out).await,
    };
    if let Err(e) = res {
        eprintln!("错误：{e:#}");
        std::process::exit(1);
    }
}

#[allow(dead_code)]
fn _unused_path(p: &Path) -> bool { p.exists() }
