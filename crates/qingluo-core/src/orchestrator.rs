use crate::commands::{parse_command, Command};
use crate::config::PrivacyMode;
use crate::core::{ActiveTask, CoreInner, ConfirmReply};
use crate::executor::{self, ExecCtx};
use crate::grounding::locate_local;
use crate::planner::{stream_turn, LineStream};
use crate::prompt::{build_system_prompt, build_user_turn, PlannerInput, StepSummary};
use crate::providers::ChatRequest;
use crate::safety::{SafetyCategory, SafetyContext, SafetyGate, SafetyVerdict};
use crate::types::*;
use qingluo_platform::scale::screen_rect_to_frame;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub struct TaskOutcome {
    pub status: TaskStatus,
    pub summary: String,
}

impl TaskOutcome {
    pub fn done(s: impl Into<String>) -> Self { Self { status: TaskStatus::Done, summary: s.into() } }
    pub fn stopped(s: impl Into<String>) -> Self { Self { status: TaskStatus::Stopped, summary: s.into() } }
    pub fn failed(s: impl Into<String>) -> Self { Self { status: TaskStatus::Failed, summary: s.into() } }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum LineFlow {
    Continue,
    Done(String),
    Fatal(TaskStatus, String),
}

#[derive(Clone, Default)]
pub(crate) struct TurnEnv {
    pub frame: Option<Frame>,
    pub elements: Vec<AxElement>,
    pub ocr: Vec<OcrLine>,
}

struct TurnExecResult {
    history: Vec<StepSummary>,
    flow: LineFlow,
    next_idx: i32,
}

/// Whether an `open` target names an installed app (URLs and filesystem paths are not app names).
fn is_app_target(target: &str) -> bool {
    let t = target.trim();
    !(t.is_empty() || t.starts_with("http://") || t.starts_with("https://") || t.starts_with("mailto:") || t.starts_with('/') || t.starts_with('~') || t.contains('/'))
}

/// Match the app the model asked to open (often Chinese alias) against the window owner's app name.
fn target_name_matches(app: &str, query: &str) -> bool {
    let a = app.trim().to_lowercase();
    let q = query.trim().to_lowercase();
    if a.is_empty() || q.is_empty() { return false; }
    const GROUPS: &[&[&str]] = &[
        &["计算器", "calculator"],
        &["微信", "wechat"],
        &["企业微信", "wecom"],
        &["飞书", "lark", "feishu"],
        &["终端", "terminal"],
        &["备忘录", "notes", "textedit", "记事本"],
        &["系统设置", "system settings"],
        &["预览", "preview"],
        &["访达", "finder"],
        &["浏览器", "safari", "google chrome", "chrome"],
    ];
    if a == q || a.contains(&q) || q.contains(&a) { return true; }
    GROUPS.iter().any(|g| g.iter().any(|x| *x == q) && g.iter().any(|x| a == *x || a.contains(x)))
}

/// A turn that only answered the user or drew screen annotations and did not touch any app
/// is a finished response: stop immediately instead of asking the model again. Overlay
/// annotations are excluded from later screenshots, so without this the model keeps retrying
/// drawings it cannot see (wasting several slow turns on a one-turn drawing task).
fn answer_only_summary(history: &[StepSummary]) -> Option<String> {
    if history.is_empty() { return None; }
    let mut answer: Option<String> = None;
    let mut drew = false;
    for h in history {
        match parse_command(&h.line) {
            Some(Command::Say { text }) => answer = Some(text),
            Some(Command::Draw(DrawOp::Card { text, .. })) => answer = Some(text),
            Some(Command::Draw(DrawOp::Clear)) => {}
            Some(Command::Draw(_)) | Some(Command::Point { .. }) | Some(Command::PointDescribe { .. }) => drew = true,
            Some(Command::Note { .. } | Command::TaskAdd { .. } | Command::TaskActivate { .. } | Command::TaskDone { .. }) => {}
            _ => return None,
        }
    }
    if let Some(a) = answer { return Some(if a.trim().is_empty() { "已完成".into() } else { a }); }
    if drew { return Some("已在屏幕上完成标注。".into()); }
    None
}

fn now_ms() -> i64 { chrono::Utc::now().timestamp_millis() }

fn trunc(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max).collect::<String>()) }
}

fn ensure_period(s: &str) -> String {
    let t = s.trim().trim_end_matches(['。', '.', '！', '!']);
    format!("{t}。")
}

pub(crate) fn add_step(core: &CoreInner, task_id: &str, idx: i32, kind: StepKind, text: String, detail: Option<String>, status: StepStatus) -> StepRecord {
    let mut s = StepRecord { id: 0, task_id: task_id.to_string(), idx, kind, text, detail, status, started_at: Some(now_ms()), duration_ms: None, observed_via: None };
    if status == StepStatus::Done || status == StepStatus::Failed || status == StepStatus::Skipped || status == StepStatus::Cancelled {
        s.duration_ms = Some(0);
    }
    let _ = core.store.add_step(&mut s);
    core.emit(CoreEvent::StepAdded { task_id: task_id.to_string(), step: s.clone() });
    s
}

pub(crate) fn finish_step(core: &CoreInner, s: &mut StepRecord, status: StepStatus, detail: Option<String>, observed_via: Option<String>) {
    let started = s.started_at.unwrap_or_else(now_ms);
    s.status = status;
    s.duration_ms = Some((now_ms() - started).max(0));
    if let Some(d) = detail { s.detail = Some(d); }
    if let Some(v) = observed_via { s.observed_via = Some(v); }
    let _ = core.store.update_step(s);
    core.emit(CoreEvent::StepUpdated { task_id: s.task_id.clone(), step: s.clone() });
}

pub(crate) fn format_ocr(lines: &[OcrLine]) -> String {
    lines.iter().take(60).map(|l| format!("{} @({},{},{},{})", l.text, l.bbox[0], l.bbox[1], l.bbox[2], l.bbox[3])).collect::<Vec<_>>().join("\n")
}

pub(crate) fn capture_turn(core: &CoreInner, active: &ActiveTask) -> Result<Frame, String> {
    let cfg = core.config();
    let private = cfg.privacy_mode == PrivacyMode::Private;
    let req_for = |target: Option<AppTarget>| CaptureRequest { display: None, private_target: target, max_edge: cfg.capture_max_edge, jpeg_quality: 72, exclude_overlay: !cfg.draw_visible };
    if private {
        let target = active.target.clone().ok_or_else(|| "私有模式缺少目标应用。请在「设置 → 隐私」里重新选择要共享的应用。".to_string())?;
        let t = Instant::now();
        return match core.platform.capture(&req_for(Some(target))) {
            Ok(f) => {
                core.clock.append(&active.task_id, "observe", t.elapsed().as_millis() as i64, "private");
                Ok(f)
            }
            Err(_) => Err(format!("无法查看「{}」的窗口，请确认窗口可见。", active.target.as_ref().map(|t| t.app_name.as_str()).unwrap_or("目标应用"))),
        };
    }
    // 后台模式只截目标应用的窗口：整屏截图会被最前面的轻落主窗口挡住，模型看不到要操作的应用。
    let mut window_err: Option<String> = None;
    if active.mode == Mode::Background {
        if let Some(target) = active.target.clone() {
            let t = Instant::now();
            match core.platform.capture(&req_for(Some(target))) {
                Ok(f) => {
                    core.clock.append(&active.task_id, "observe", t.elapsed().as_millis() as i64, "window");
                    return Ok(f);
                }
                Err(e) => { window_err = Some(e.0); }
            }
        }
    }
    let t = Instant::now();
    match core.platform.capture(&req_for(None)) {
        Ok(f) => {
            let detail = match window_err { Some(e) => format!("whole; window_err={}", trunc(&e, 90)), None => "whole".to_string() };
            core.clock.append(&active.task_id, "observe", t.elapsed().as_millis() as i64, &detail);
            Ok(f)
        }
        Err(_) => Err("无法查看屏幕，请开启屏幕录制权限后重试。".to_string()),
    }
}

pub(crate) fn build_env(core: &CoreInner, active: &ActiveTask, frame: &Frame) -> TurnEnv {
    let mut elements = Vec::new();
    if let Some(target) = &active.target {
        if let Ok(els) = core.platform.ax_elements(target) {
            for mut e in els {
                if e.secure { continue; }
                if let Some(f) = e.frame {
                    let mapped = screen_rect_to_frame(f, frame.width, frame.height, frame.display_origin, frame.display_size);
                    // Keep only elements visible inside the captured window/frame (drops other windows and the menu bar).
                    let m = mapped;
                    if m[0] + m[2] <= 0.0 || m[1] + m[3] <= 0.0 || m[0] >= frame.width as f64 || m[1] >= frame.height as f64 { continue; }
                    e.frame = Some(mapped);
                }
                e.value = None;
                elements.push(e);
            }
        }
    }
    // Browser/Electron trees list tabs, toolbars and extensions before the page itself; put page links and
    // editable fields first so the model gets actionable #N ids instead of guessing coordinates.
    elements.sort_by_key(|e| match e.role.as_str() {
        "链接" => 0,
        "输入框" | "文本域" | "搜索框" | "组合框" => 1,
        "按钮" => 2,
        "复选框" | "单选框" | "下拉菜单" | "菜单项" | "标签页" | "开关" | "滑块" => 3,
        _ => 4,
    });
    elements.truncate(90);
    // 视觉模型直接看截图，不需要跑系统 OCR（每轮省一次 osascript + Vision 启动）。
    let ocr = if active.setup.vision && active.mode != Mode::Guide { Vec::new() } else { core.platform.ocr(frame).unwrap_or_default() };
    TurnEnv { frame: Some(frame.clone()), elements, ocr }
}

fn element_label_for(env: &TurnEnv, cmd: &Command) -> Option<String> {
    match cmd {
        Command::PressElement { n } | Command::TypeElement { n, .. } | Command::FocusElement { n } => env.elements.iter().find(|e| e.index == *n).map(|e| e.label.clone()),
        Command::Click { x, y, .. } | Command::Double { x, y } => {
            let (fx, fy) = (*x as f64, *y as f64);
            if let Some(e) = env.elements.iter().find(|e| !e.secure && e.frame.map(|f| fx >= f[0] && fx <= f[0] + f[2] && fy >= f[1] && fy <= f[1] + f[3]).unwrap_or(false)) {
                return Some(e.label.clone());
            }
            let mut best: Option<(i32, &str)> = None;
            for l in &env.ocr {
                let b = l.bbox;
                if fx >= b[0] as f64 && fx <= (b[0] + b[2]) as f64 && fy >= b[1] as f64 && fy <= (b[1] + b[3]) as f64 {
                    let area = b[2].max(1) * b[3].max(1);
                    if best.map(|(a, _)| area < a).unwrap_or(true) { best = Some((area, l.text.as_str())); }
                }
            }
            best.map(|(_, t)| t.to_string())
        }
        _ => None,
    }
}

fn confirm_anchor(env: &TurnEnv, cmd: &Command) -> Option<[f64; 2]> {
    match cmd {
        Command::Click { x, y, .. } | Command::Double { x, y } => Some([*x as f64, *y as f64]),
        Command::PressElement { n } | Command::TypeElement { n, .. } | Command::FocusElement { n } => {
            env.elements.iter().find(|e| e.index == *n).and_then(|e| e.frame).map(|f| [f[0] + f[2] / 2.0, f[1] + f[3] / 2.0])
        }
        _ => None,
    }
}

async fn wait_for_confirm(core: &Arc<CoreInner>, active: &ActiveTask, env: &TurnEnv, idx: &mut i32, category: SafetyCategory, title: &str, detail: &str, cmd: &Command) -> (bool, String) {
    let cfg = core.config();
    let timeout_s = cfg.confirm_timeout_s.max(1);
    let id = uuid::Uuid::new_v4().simple().to_string();
    let (tx, rx) = tokio::sync::oneshot::channel::<ConfirmReply>();
    core.confirm_waiters.lock().unwrap().insert(id.clone(), tx);
    let request = ConfirmRequest {
        id: id.clone(),
        task_id: active.task_id.clone(),
        title: title.to_string(),
        detail: detail.to_string(),
        category: category.as_str().to_string(),
        expires_at_ms: now_ms() + timeout_s as i64 * 1000,
        anchor: confirm_anchor(env, cmd),
    };
    let mut step = add_step(core, &active.task_id, { *idx += 1; *idx }, StepKind::Confirm, title.to_string(), Some(detail.to_string()), StepStatus::Running);
    core.set_companion(CompanionState::Paused);
    core.emit(CoreEvent::ConfirmRequest { request });

    let (approved, reason) = tokio::select! {
        r = rx => match r {
            Ok(reply) => (reply.approved, reply.reason),
            Err(_) => (false, "确认已取消，未执行该操作".to_string()),
        },
        _ = tokio::time::sleep(Duration::from_secs(timeout_s)) => (false, format!("等待确认超时（{timeout_s} 秒），未执行该操作")),
        _ = active.cancel.cancelled() => (false, "任务已停止，未执行该操作".to_string()),
    };
    core.confirm_waiters.lock().unwrap().remove(&id);
    core.emit(CoreEvent::ConfirmResolved { id, approved, reason: reason.clone() });
    finish_step(core, &mut step, if approved { StepStatus::Done } else { StepStatus::Cancelled }, Some(reason.clone()), None);
    if approved {
        core.set_companion(CompanionState::Working);
    } else {
        core.set_companion(CompanionState::Working);
    }
    (approved, reason)
}

pub(crate) async fn execute_line(
    core: &Arc<CoreInner>,
    active: &ActiveTask,
    env: &TurnEnv,
    held_keys: &Arc<Mutex<Vec<String>>>,
    held_mouse: &Arc<Mutex<Vec<MouseButton>>>,
    subtasks: &mut Vec<(String, bool)>,
    idx: &mut i32,
    line: &str,
    norm1000: bool,
) -> (LineFlow, Option<StepSummary>) {
    let Some(cmd) = parse_command(line) else { return (LineFlow::Continue, None); };
    let cmd = if norm1000 {
        match &env.frame { Some(f) => crate::commands::command_to_pixels(cmd, f.width, f.height), None => cmd }
    } else { cmd };
    let task_id = active.task_id.as_str();

    match &cmd {
        Command::Say { text } => {
            let mut s = add_step(core, task_id, { *idx += 1; *idx }, StepKind::Say, text.clone(), None, StepStatus::Running);
            finish_step(core, &mut s, StepStatus::Done, None, Some("noop".into()));
            core.emit(CoreEvent::Say { task_id: task_id.to_string(), text: text.clone() });
            core.emit(CoreEvent::Speak { text: text.clone() });
            if let Some(f) = core.hooks.lock().unwrap().speak.clone() { f(text); }
            return (LineFlow::Continue, Some(StepSummary { line: line.to_string(), result: "已显示回答".into() }));
        }
        Command::Done { summary } => {
            let mut s = add_step(core, task_id, { *idx += 1; *idx }, StepKind::Answer, summary.clone(), None, StepStatus::Running);
            finish_step(core, &mut s, StepStatus::Done, None, Some("noop".into()));
            core.emit(CoreEvent::Answer { task_id: task_id.to_string(), text: summary.clone() });
            core.emit(CoreEvent::Speak { text: summary.clone() });
            if let Some(f) = core.hooks.lock().unwrap().speak.clone() { f(summary); }
            return (LineFlow::Done(summary.clone()), Some(StepSummary { line: line.to_string(), result: "任务完成".into() }));
        }
        Command::Note { text } => {
            let mut s = add_step(core, task_id, { *idx += 1; *idx }, StepKind::Info, format!("记住：{}", trunc(text, 40)), None, StepStatus::Running);
            let res = match core.store.add_memory(text, now_ms()) {
                Ok(_) => (StepStatus::Done, "已记住".to_string()),
                Err(e) => (StepStatus::Failed, e),
            };
            if res.0 == StepStatus::Done { core.emit(CoreEvent::Notice { level: "info".into(), message: "已记住一条偏好，可在「设置 → 隐私 → 记忆」查看或删除。".into() }); }
            finish_step(core, &mut s, res.0, Some(res.1.clone()), Some("noop".into()));
            return (LineFlow::Continue, Some(StepSummary { line: line.to_string(), result: res.1 }));
        }
        Command::TaskAdd { text } => {
            subtasks.push((text.clone(), false));
            let mut s = add_step(core, task_id, { *idx += 1; *idx }, StepKind::Info, format!("子任务：{}", trunc(text, 40)), None, StepStatus::Running);
            finish_step(core, &mut s, StepStatus::Done, None, Some("noop".into()));
            core.emit(CoreEvent::Notice { level: "info".into(), message: format!("已记下子任务：{}", trunc(text, 40)) });
            return (LineFlow::Continue, Some(StepSummary { line: line.to_string(), result: "已添加子任务".into() }));
        }
        Command::TaskActivate { id } => {
            let mut found = false;
            for (i, (t, done)) in subtasks.iter().enumerate() {
                if t.contains(id.as_str()) || i.to_string() == *id { found = true; let _ = done; }
            }
            let mut s = add_step(core, task_id, { *idx += 1; *idx }, StepKind::Info, format!("切换到子任务 {id}"), None, StepStatus::Running);
            finish_step(core, &mut s, if found { StepStatus::Done } else { StepStatus::Skipped }, Some(if found { "已切换".into() } else { "没有找到该子任务".into() }), Some("noop".into()));
            return (LineFlow::Continue, Some(StepSummary { line: line.to_string(), result: if found { "已切换子任务".into() } else { "没有找到该子任务".into() } }));
        }
        Command::TaskDone { id } => {
            let mut found = false;
            for (t, done) in subtasks.iter_mut() { if t.contains(id.as_str()) { *done = true; found = true; } }
            let mut s = add_step(core, task_id, { *idx += 1; *idx }, StepKind::Info, format!("完成子任务 {id}"), None, StepStatus::Running);
            finish_step(core, &mut s, if found { StepStatus::Done } else { StepStatus::Skipped }, None, Some("noop".into()));
            return (LineFlow::Continue, Some(StepSummary { line: line.to_string(), result: if found { "子任务已标记完成".into() } else { "没有找到该子任务".into() } }));
        }
        Command::Wait { ms } => {
            let mut s = add_step(core, task_id, { *idx += 1; *idx }, StepKind::Command, format!("等待 {ms} 毫秒"), Some(line.to_string()), StepStatus::Running);
            let canc = tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis((*ms).clamp(0, 10_000))) => false,
                _ = active.cancel.cancelled() => true,
            };
            if canc {
                finish_step(core, &mut s, StepStatus::Cancelled, Some("任务已停止".into()), Some("noop".into()));
                return (LineFlow::Fatal(TaskStatus::Stopped, "已停止".into()), Some(StepSummary { line: line.to_string(), result: "已停止".into() }));
            }
            finish_step(core, &mut s, StepStatus::Done, None, Some("noop".into()));
            return (LineFlow::Continue, Some(StepSummary { line: line.to_string(), result: format!("已等待 {ms} 毫秒") }));
        }
        Command::PointDescribe { text } => {
            let found = locate_local(text, &env.elements, &env.ocr);
            match found {
                Some(loc) => {
                    let mut s = add_step(core, task_id, { *idx += 1; *idx }, StepKind::Command, format!("指向「{}」", trunc(text, 28)), Some(line.to_string()), StepStatus::Running);
                    let op = DrawOp::Point { x: loc.x, y: loc.y, label: Some(text.clone()), describe: Some(text.clone()) };
                    core.emit(CoreEvent::Draw { task_id: Some(task_id.to_string()), op });
                    finish_step(core, &mut s, StepStatus::Done, Some(format!("指向「{}」({:.0}, {:.0})", trunc(&loc.label, 20), loc.x, loc.y)), Some("overlay".into()));
                    return (LineFlow::Continue, Some(StepSummary { line: line.to_string(), result: format!("已指向「{}」", trunc(&loc.label, 20)) }));
                }
                None => {
                    let mut s = add_step(core, task_id, { *idx += 1; *idx }, StepKind::Command, format!("指向「{}」", trunc(text, 28)), Some(line.to_string()), StepStatus::Running);
                    finish_step(core, &mut s, StepStatus::Failed, Some(format!("没有在屏幕上找到「{}」", trunc(text, 24))), Some("overlay".into()));
                    return (LineFlow::Continue, Some(StepSummary { line: line.to_string(), result: format!("未找到「{}」，换一个描述或直接给出坐标", trunc(text, 24)) }));
                }
            }
        }
        _ => {}
    }

    // Acting commands go through the safety gate; draw/non-acting commands skip it.
    if cmd.is_acting() {
        // 没有辅助功能权限时，系统会对每次点击/输入/滚动弹「辅助功能访问」弹窗并拦截事件。
        // 直接在这里停下并说明去哪开启，既不触发系统弹窗，也不让任务空转。
        let needs_ax = !matches!(cmd, Command::Open { .. });
        if needs_ax && active.mode != Mode::DryRun && !core.platform.permissions().accessibility {
            let msg = "需要「辅助功能」权限，请到系统设置中开启后重试。".to_string();
            let mut s = add_step(core, task_id, { *idx += 1; *idx }, StepKind::Command, cmd.label(), Some(line.to_string()), StepStatus::Running);
            finish_step(core, &mut s, StepStatus::Failed, Some(msg.clone()), Some("noop".into()));
            return (LineFlow::Fatal(TaskStatus::Stopped, msg), Some(StepSummary { line: line.to_string(), result: "缺少辅助功能权限，未执行".into() }));
        }
        let cfg = core.config();
        let label = element_label_for(env, &cmd);
        let app_name = active.target.as_ref().map(|t| t.app_name.as_str());
        let risk = active.setup.decider.risk(&cmd.label(), &active.prompt, app_name, label.as_deref()).await;
        let t = Instant::now();
        let ctx = SafetyContext {
            mode: active.mode,
            prompt: active.prompt.clone(),
            target_app: app_name.map(|s| s.to_string()),
            element_label: label.clone(),
            confirmations_enabled: cfg.confirmations,
            secure_target: core.platform.secure_focus(active.target.as_ref()),
            risk,
            os: core.platform.os(),
        };
        let verdict = SafetyGate::new().check(&cmd, &ctx);
        core.clock.append(task_id, "safety", t.elapsed().as_millis() as i64, &cmd.label());
        match verdict {
            SafetyVerdict::Allow => {}
            SafetyVerdict::Deny { reason } => {
                let mut s = add_step(core, task_id, { *idx += 1; *idx }, StepKind::Command, cmd.label(), Some(line.to_string()), StepStatus::Running);
                finish_step(core, &mut s, StepStatus::Failed, Some(reason.clone()), Some("noop".into()));
                return (LineFlow::Fatal(TaskStatus::Stopped, reason), Some(StepSummary { line: line.to_string(), result: "被安全规则拒绝".into() }));
            }
            SafetyVerdict::Confirm { category, title, detail } => {
                let (approved, reason) = wait_for_confirm(core, active, env, idx, category, &title, &detail, &cmd).await;
                if !approved {
                    let summary = if reason.contains("未执行") { format!("{title}：{}", ensure_period(&reason)) } else { format!("{title}：{}，未执行该操作。", reason.trim().trim_end_matches(['。', '，'])) };
                    return (LineFlow::Fatal(TaskStatus::Stopped, summary), Some(StepSummary { line: line.to_string(), result: format!("未确认：{reason}") }));
                }
            }
        }
    }

    // Execute the command.
    let mut step = add_step(core, task_id, { *idx += 1; *idx }, StepKind::Command, cmd.label(), Some(line.to_string()), StepStatus::Running);
    let t = Instant::now();
    let exec_ctx = ExecCtx {
        mode: active.mode,
        platform: core.platform.as_ref(),
        task_id,
        target: active.target.as_ref(),
        frame: env.frame.as_ref(),
        elements: &env.elements,
        events: &core.events,
        held_keys: held_keys.as_ref(),
        held_mouse: held_mouse.as_ref(),
    };
    let res = executor::execute(&cmd, &exec_ctx);
    core.clock.append(task_id, "execute", t.elapsed().as_millis() as i64, &cmd.label());
    match res {
        Ok(out) => {
            finish_step(core, &mut step, StepStatus::Done, Some(out.detail.clone()), Some(out.observed_via.clone()));
            (LineFlow::Continue, Some(StepSummary { line: line.to_string(), result: format!("成功：{}", out.detail) }))
        }
        Err(e) => {
            finish_step(core, &mut step, StepStatus::Failed, Some(e.message.clone()), Some("noop".into()));
            if e.denied {
                (LineFlow::Fatal(TaskStatus::Stopped, e.message.clone()), Some(StepSummary { line: line.to_string(), result: format!("已拒绝：{}", e.message) }))
            } else {
                (LineFlow::Continue, Some(StepSummary { line: line.to_string(), result: format!("失败：{}", e.message) }))
            }
        }
    }
}

async fn consume_lines(
    core: Arc<CoreInner>,
    active: ActiveTask,
    env: TurnEnv,
    held_keys: Arc<Mutex<Vec<String>>>,
    held_mouse: Arc<Mutex<Vec<MouseButton>>>,
    mut rx: UnboundedReceiver<String>,
    mut idx: i32,
) -> TurnExecResult {
    let mut history = Vec::new();
    let mut flow = LineFlow::Continue;
    let mut subtasks: Vec<(String, bool)> = Vec::new();
    while let Some(line) = rx.recv().await {
        if !matches!(flow, LineFlow::Continue) { continue; }
        if active.cancel.is_cancelled() {
            flow = LineFlow::Fatal(TaskStatus::Stopped, "已停止".into());
            continue;
        }
        let (f, h) = execute_line(&core, &active, &env, &held_keys, &held_mouse, &mut subtasks, &mut idx, &line, active.setup.norm1000).await;
        if let Some(h) = h { history.push(h); }
        flow = f;
    }
    TurnExecResult { history, flow, next_idx: idx }
}

pub(crate) async fn run_task(core: Arc<CoreInner>, task_id: String) {
    let active = core.runtime.lock().unwrap().active.clone();
    let Some(active) = active else { return; };
    if active.task_id != task_id { return; }
    let held_keys = Arc::new(Mutex::new(Vec::new()));
    let held_mouse = Arc::new(Mutex::new(Vec::new()));
    let outcome = match run_task_inner(&core, &active, &held_keys, &held_mouse, None, None).await {
        Ok(o) => o,
        Err(e) => TaskOutcome::failed(e),
    };
    executor::release_held(core.platform.as_ref(), &held_keys, &held_mouse);

    let finished_at = now_ms();
    let _ = core.store.finish_task(&task_id, outcome.status, &outcome.summary, finished_at);
    let total = core.store.get_task(&task_id).and_then(|t| t.duration_ms).unwrap_or(0);
    core.clock.append(&task_id, "total", total.max(0), "");
    // Clear the active slot *before* announcing completion so callers can immediately start the next task.
    let companion = {
        let mut rt = core.runtime.lock().unwrap();
        if rt.active.as_ref().map(|a| a.task_id == task_id).unwrap_or(false) { rt.active = None; }
        rt.companion = match outcome.status { TaskStatus::Done => CompanionState::Done, TaskStatus::Failed => CompanionState::Error, _ => CompanionState::Idle };
        rt.companion
    };
    if let Some(task) = core.store.get_task(&task_id) { core.emit(CoreEvent::TaskUpdated { task }); }
    core.emit(CoreEvent::TaskFinished { task_id: task_id.clone(), status: outcome.status, summary: outcome.summary.clone() });
    if outcome.status == TaskStatus::Failed {
        core.emit(CoreEvent::Notice { level: "error".into(), message: outcome.summary.clone() });
    }
    core.emit(CoreEvent::State { state: companion });
    if outcome.status == TaskStatus::Done {
        let c = core.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1800)).await;
            let mut rt = c.runtime.lock().unwrap();
            if rt.active.is_none() && rt.companion == CompanionState::Done {
                rt.companion = CompanionState::Idle;
                drop(rt);
                c.emit(CoreEvent::State { state: CompanionState::Idle });
            }
        });
    }
}

pub(crate) async fn run_task_inner(
    core: &Arc<CoreInner>,
    active: &ActiveTask,
    held_keys: &Arc<Mutex<Vec<String>>>,
    held_mouse: &Arc<Mutex<Vec<MouseButton>>>,
    routine_instruction: Option<String>,
    routine_start_idx: Option<i32>,
) -> Result<TaskOutcome, String> {
    let cfg = core.config();
    let mut step_idx = routine_start_idx.unwrap_or(0);

    // ---- 0. Explicit command lines (MCP `act`) ----
    if let Some(lines) = &active.direct_lines {
        let frame = match capture_turn(core, active) { Ok(f) => f, Err(e) => return Ok(TaskOutcome::failed(e)) };
        let env = build_env(core, active, &frame);
        let mut subtasks = Vec::new();
        let mut idx = step_idx;
        for line in lines {
            if active.cancel.is_cancelled() { return Ok(TaskOutcome::stopped("已停止")); }
            let (flow, _h) = execute_line(core, active, &env, held_keys, held_mouse, &mut subtasks, &mut idx, line, false).await;
            match flow {
                LineFlow::Fatal(status, summary) => return Ok(TaskOutcome { status, summary }),
                LineFlow::Done(summary) => return Ok(TaskOutcome::done(summary)),
                LineFlow::Continue => {}
            }
        }
        return Ok(TaskOutcome::done("已执行完给定的命令。"));
    }

    // ---- 1. Instant commands (no model) ----
    let initial_frame = capture_turn(core, active).ok();
    let (vw, vh) = initial_frame.as_ref().map(|f| (f.width, f.height)).unwrap_or_else(|| core.platform.screen_size().unwrap_or((1280, 720)));
    let pointer = if active.source == "voice" {
        let cursor = core.platform.cursor_position().unwrap_or((vw as i32 / 2, vh as i32 / 2));
        if let Some(f) = &initial_frame {
            let (fx, fy) = {
                let sx = if f.display_size[0] == 0 { 1.0 } else { f.width as f64 / f.display_size[0] as f64 };
                let sy = if f.display_size[1] == 0 { 1.0 } else { f.height as f64 / f.display_size[1] as f64 };
                (((cursor.0 - f.display_origin[0]) as f64 * sx).round() as i32, ((cursor.1 - f.display_origin[1]) as f64 * sy).round() as i32)
            };
            Some((fx.clamp(0, vw as i32 - 1), fy.clamp(0, vh as i32 - 1)))
        } else { Some(cursor) }
    } else { None };
    if routine_instruction.is_none() && active.mode != Mode::Guide {
        let matched = core.instant.lock().unwrap().match_text(&active.prompt, (vw, vh), pointer, core.platform.os(), now_ms());
        if let Some(m) = matched {
            // Routine invocation: "运行例程 X" / "run X".
            if m.commands.len() == 1 {
                if let Command::Open { target } = &m.commands[0] {
                    if let Some(name) = target.strip_prefix("routine:") {
                        return crate::routines::run_named_routine(core, active, name, held_keys, held_mouse, step_idx).await;
                    }
                }
            }
            // AX tree + OCR 很慢；只有需要元素编号/文字定位的快捷指令才构建环境。
            let needs_env = m.commands.iter().any(|c| matches!(
                c,
                Command::PressElement { .. } | Command::TypeElement { .. } | Command::FocusElement { .. } | Command::PointDescribe { .. }
                    | Command::Draw(DrawOp::Label { element: Some(_), .. }) | Command::Draw(DrawOp::Card { element: Some(_), .. })
            ));
            let env = if needs_env {
                match &initial_frame {
                    Some(f) => build_env(core, active, f),
                    None => TurnEnv::default(),
                }
            } else { TurnEnv::default() };
            let mut s = add_step(core, &active.task_id, { step_idx += 1; step_idx }, StepKind::Plan, format!("识别为快捷指令：{}", m.label), None, StepStatus::Done);
            finish_step(core, &mut s, StepStatus::Done, Some("无需调用模型，毫秒级执行".into()), Some("noop".into()));
            let mut subtasks = Vec::new();
            let mut history = Vec::new();
            for cmd in &m.commands {
                let line = command_to_line(cmd);
                let mut fake_env = env.clone();
                let (flow, h) = execute_line(core, active, &mut fake_env, held_keys, held_mouse, &mut subtasks, &mut step_idx, &line, false).await;
                if let Some(h) = h { history.push(h); }
                match flow {
                    LineFlow::Fatal(status, summary) => return Ok(TaskOutcome { status, summary }),
                    LineFlow::Done(summary) => return Ok(TaskOutcome::done(summary)),
                    LineFlow::Continue => {}
                }
            }
            let _ = history;
            return Ok(TaskOutcome::done(format!("已完成：{}", m.label)));
        }
    }

    // ---- 2. Planner loop ----
    // 目标应用在任务中可能变化（open 之后会切到新应用），所以持有一份可变副本；
    // cancel 令牌 clone 后与原任务共享，外部停止依然生效。
    let mut active = active.clone();
    let mut refresh_target = active.private_app.is_none() && active.target.as_ref().map(crate::core::is_self_target).unwrap_or(true);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(cfg.max_seconds.max(1));
    let mut history: Vec<StepSummary> = Vec::new();
    let subtasks: Vec<(String, bool)> = Vec::new();
    let mut instruction = routine_instruction;
    let mut turns = 0u32;
    let max_turns = cfg.max_turns.max(1);
    let mut last_frame_sig: Option<u64> = None;
    let mut last_turn_acted = false;
    let mut no_progress_turns = 0u32;
    // The frame captured for the instant-command check is still fresh for the first planner turn.
    let mut initial_frame_valid = initial_frame.is_some();
    let mut stream_hint: Option<String> = None;

    loop {
        if active.cancel.is_cancelled() { return Ok(TaskOutcome::stopped("已停止")); }
        if turns >= max_turns {
            return Ok(TaskOutcome::stopped(format!("已达到最大轮数（{max_turns} 轮），任务停止。可以把任务拆小一点再试。")));
        }
        if tokio::time::Instant::now() >= deadline {
            return Ok(TaskOutcome::stopped(format!("已超过最长运行时间（{} 秒），任务停止。", cfg.max_seconds)));
        }
        // 连续等待没有进展：提醒模型；再多就直接停下，避免一直空等耗尽轮数。
        let trailing_waits = history.iter().rev().take_while(|h| h.line.trim_start().starts_with("wait ")).count();
        if trailing_waits >= 6 {
            return Ok(TaskOutcome::stopped(format!("已经连续等待 {trailing_waits} 次，界面没有新的进展，任务停止。请检查当前画面后再试。")));
        }
        if core.config().privacy_mode != PrivacyMode::Private && (refresh_target || active.target.as_ref().map(crate::core::is_self_target).unwrap_or(true)) {
            let before_target = active.target.clone();
            if let Some(t) = crate::core::resolve_target(core.platform.as_ref()) { active.target = Some(t); }
            if active.target != before_target { initial_frame_valid = false; }
            refresh_target = false;
        }
        turns += 1;

        let frame = if turns == 1 && initial_frame_valid {
            match initial_frame.clone() {
                Some(f) => f,
                None => match capture_turn(core, &active) { Ok(f) => f, Err(e) => return Ok(TaskOutcome::failed(e)) },
            }
        } else {
            match capture_turn(core, &active) { Ok(f) => f, Err(e) => return Ok(TaskOutcome::failed(e)) }
        };
        let env = {
            let t_env = Instant::now();
            let env = build_env(core, &active, &frame);
            core.clock.append(&active.task_id, "elements", t_env.elapsed().as_millis() as i64, &format!("{}", env.elements.len()));
            env
        };
        let frame_sig = { let mut h = DefaultHasher::new(); frame.jpeg.hash(&mut h); h.finish() };
        let frame_unchanged = last_frame_sig == Some(frame_sig);
        last_frame_sig = Some(frame_sig);
        if frame_unchanged {
            if last_turn_acted { no_progress_turns += 1; } else { no_progress_turns = 0; }
        } else {
            no_progress_turns = 0;
        }
        let no_progress_limit = 4u32;
        if no_progress_turns >= no_progress_limit {
            return Ok(TaskOutcome::stopped(format!(
                "连续 {no_progress_turns} 次操作后画面都没有变化，任务已停止。当前窗口可能不支持自动操作，可以手动处理，或把任务拆小一点再试。"
            )));
        }
        let notes: Vec<String> = if cfg.app_notes_enabled {
            match &active.target {
                Some(t) => {
                    let app = t.app_name.to_ascii_lowercase();
                    core.store.list_notes().into_iter().filter(|n| {
                        let k = n.app_key.to_ascii_lowercase();
                        let nm = n.app_name.to_ascii_lowercase();
                        k == app || nm == app || app.contains(&k) || k.contains(&app) || nm.contains(&app) || app.contains(&nm)
                    }).map(|n| n.content).take(5).collect()
                }
                None => vec![],
            }
        } else { vec![] };
        let memory: Vec<String> = if cfg.memory_enabled {
            let mut m: Vec<String> = core.store.list_memories().into_iter().map(|x| x.content).collect();
            m.truncate(6);
            m.reverse();
            m
        } else { vec![] };
        let mut extra_parts: Vec<String> = Vec::new();
        if !subtasks.is_empty() {
            extra_parts.push(subtasks.iter().map(|(t, d)| format!("- [{}] {}", if *d { "已完成" } else { "未完成" }, t)).collect::<Vec<_>>().join("\n"));
        }
        if let Some(hint) = stream_hint.take() {
            extra_parts.push(hint);
        }
        if trailing_waits >= 2 {
            extra_parts.push(format!("提醒：你已经连续等待了 {trailing_waits} 次，画面仍没有新的变化。不要继续 wait；请直接根据当前画面执行下一步（点击、输入、滚动等），或者用 say/done 说明当前情况。"));
        }
        if frame_unchanged {
            if no_progress_turns >= 2 {
                extra_parts.push(format!("提醒：已经连续 {no_progress_turns} 次操作后截图完全没有变化，说明这些操作没有生效。不要再重复相同命令；请换用其他方法，或者直接根据当前画面用 say/card 回答并输出 done。"));
            } else {
                extra_parts.push("提醒：上一轮操作后截图完全没有变化，相关命令很可能没有生效。不要重复同一条命令；优先改用元素编号 #N 或另一种方法，或者直接根据当前画面作答并输出 done。".into());
            }
        }
        let extra_context = if extra_parts.is_empty() { None } else { Some(extra_parts.join("\n")) };

        let input = PlannerInput {
            mode: active.mode,
            task_prompt: active.prompt.clone(),
            target_app: active.target.as_ref().map(|t| t.app_name.clone()),
            elements: env.elements.clone(),
            notes,
            memory,
            history: history.clone(),
            ocr_text: if active.setup.vision { None } else { Some(format_ocr(&env.ocr)) },
            show_image: active.setup.vision,
            os: core.platform.os(),
            frame_size: (frame.width, frame.height),
            display_size: (frame.display_size[0], frame.display_size[1]),
            coord_norm1000: active.setup.norm1000,
            instruction: instruction.take(),
            extra_context,
        };
        let req = ChatRequest {
            model: active.setup.model.clone(),
            system: Some(build_system_prompt(&input)),
            user_text: build_user_turn(&input),
            images: if active.setup.vision { vec![frame.b64()] } else { vec![] },
            max_tokens: 700,
            temperature: 0.2,
            json_mode: false,
        };

        let dispatch_start = Instant::now();
        let (mut rx, stream_handle) = stream_turn(active.setup.backend.clone(), req);
        let (line_tx, line_rx) = unbounded_channel::<String>();
        let exec_handle = tokio::spawn(consume_lines(core.clone(), active.clone(), env.clone(), held_keys.clone(), held_mouse.clone(), line_rx, step_idx));

        let mut line_stream = LineStream::new();
        let mut first_token_recorded = false;
        let mut cancelled_mid_stream = false;
        let mut timed_out = false;
        let mut stalled = false;
        let mut terminal_seen = false;
        let mut prose_aborted = false;
        let tokens_start = Instant::now();
        let mut stall_deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        loop {
            tokio::select! {
                _ = active.cancel.cancelled() => { cancelled_mid_stream = true; break; }
                _ = tokio::time::sleep_until(deadline) => { timed_out = true; break; }
                _ = tokio::time::sleep_until(stall_deadline) => { stalled = true; break; }
                ev = rx.recv() => match ev {
                    Some(crate::providers::StreamEvent::Delta(d)) => {
                        stall_deadline = tokio::time::Instant::now() + Duration::from_secs(60);
                        if !first_token_recorded {
                            first_token_recorded = true;
                            core.clock.append(&active.task_id, "first_token", tokens_start.elapsed().as_millis() as i64, "");
                        }
                        core.emit(CoreEvent::PlanDelta { task_id: active.task_id.clone(), text: d.clone() });
                        let mut lines = Vec::new();
                        line_stream.push(&d, &mut lines);
                        for l in lines {
                            if matches!(parse_command(&l), Some(Command::Done { .. })) { terminal_seen = true; }
                            core.emit(CoreEvent::CommandParsed { task_id: active.task_id.clone(), index: turns, line: l.clone() });
                            let _ = line_tx.send(l);
                        }
                        if terminal_seen { break; }
                        // Models occasionally slip into long prose/analysis instead of commands (ignored by
                        // LineStream). Abort early instead of waiting for hundreds of useless tokens.
                        if line_stream.dropped_chars >= 120 {
                            prose_aborted = true;
                            break;
                        }
                    }
                    Some(crate::providers::StreamEvent::Done) | None => break,
                }
            }
        }
        if timed_out || stalled {
            stream_handle.abort();
            active.cancel.cancel();
            drop(line_tx);
            if timed_out {
                return Ok(TaskOutcome::stopped(format!("已超过最长运行时间（{} 秒），任务停止。", cfg.max_seconds)));
            }
            return Ok(TaskOutcome::failed("模型服务超过 60 秒没有响应，任务已停止。请检查网络，或在「设置 → 模型服务」里换一个更快的模型。"));
        }
        if prose_aborted {
            stream_handle.abort();
            stream_hint = Some("上一轮输出了分析/解释文字而不是命令，已被系统中止。不要输出思考、分析或解释，只输出可执行命令行；任务已完成就直接输出 say + done。".into());
        }
        if !cancelled_mid_stream && !terminal_seen && !prose_aborted {
            let mut tail = Vec::new();
            line_stream.finish(&mut tail);
            for l in tail {
                core.emit(CoreEvent::CommandParsed { task_id: active.task_id.clone(), index: turns, line: l.clone() });
                let _ = line_tx.send(l);
            }
        }
        core.clock.append(&active.task_id, "dispatch", dispatch_start.elapsed().as_millis() as i64, "");
        if cancelled_mid_stream || terminal_seen || prose_aborted { stream_handle.abort(); }
        drop(line_tx);
        let result = match tokio::time::timeout_at(deadline, exec_handle).await {
            Ok(r) => r.unwrap_or(TurnExecResult { history: vec![], flow: LineFlow::Continue, next_idx: step_idx }),
            Err(_) => {
                active.cancel.cancel();
                stream_handle.abort();
                return Ok(TaskOutcome::stopped(format!("已超过最长运行时间（{} 秒），任务停止。", cfg.max_seconds)));
            }
        };
        step_idx = result.next_idx;
        let last_open = result.history.iter().rev().find_map(|h| match parse_command(&h.line) {
            Some(Command::Open { target }) => Some(target),
            _ => None,
        });
        if let Some(target) = last_open {
            // `open` returns before the new window appears; poll briefly so the next turn targets the
            // opened app/page instead of typing into whatever app happened to be frontmost before.
            let previous = active.target.clone();
            let mut found = None;
            // 20 -> 40 iterations: cold-launching a browser can take >1.5s; wait up to 3s so the
            // next turn targets the new window instead of re-issuing the same open command.
            for _ in 0..40 {
                if active.cancel.is_cancelled() { break; }
                if is_app_target(&target) {
                    if let Ok(ts) = core.platform.list_targets() {
                        if let Some(t) = ts.into_iter().find(|t| crate::core::usable_target(t) && target_name_matches(&t.app_name, &target)) {
                            found = Some(t);
                            break;
                        }
                    }
                } else if let Some(t) = crate::core::resolve_target(core.platform.as_ref()) {
                    let switched = previous.as_ref().map(|p| p.pid != t.pid || p.app_name != t.app_name).unwrap_or(true);
                    if switched { found = Some(t); break; }
                }
                tokio::time::sleep(Duration::from_millis(75)).await;
            }
            if let Some(t) = found {
                active.target = Some(t);
                refresh_target = false;
                initial_frame_valid = false;
            } else {
                refresh_target = true;
            }
        }
        let answer_only = answer_only_summary(&result.history);
        last_turn_acted = result.history.iter().any(|h| parse_command(&h.line).map(|c| c.is_acting()).unwrap_or(false));
        history.extend(result.history);
        let had_history = !history.is_empty();
        let terminal_flow = matches!(result.flow, LineFlow::Done(_) | LineFlow::Fatal(..));
        let stream_res = if cancelled_mid_stream || terminal_flow || prose_aborted {
            // The turn already produced its final line or was aborted as prose; don't wait for trailing tokens.
            stream_handle.abort();
            Ok(())
        } else {
            match tokio::time::timeout_at(deadline, stream_handle).await {
                Ok(r) => r.unwrap_or_else(|e| Err(crate::providers::ProviderError::new(format!("规划任务异常结束：{e}")))),
                Err(_) => {
                    active.cancel.cancel();
                    return Ok(TaskOutcome::stopped(format!("已超过最长运行时间（{} 秒），任务停止。", cfg.max_seconds)));
                }
            }
        };

        if active.cancel.is_cancelled() {
            return Ok(TaskOutcome::stopped("已停止"));
        }
        match result.flow {
            LineFlow::Fatal(status, summary) => return Ok(TaskOutcome { status, summary }),
            LineFlow::Done(summary) => {
                if active.setup.decider.is_done(&active.prompt, &summary).await {
                    return Ok(TaskOutcome::done(if summary.trim().is_empty() { "已完成".into() } else { summary }));
                }
                history.push(StepSummary { line: "done".into(), result: "完成判断器认为任务尚未完成，请继续处理。".into() });
                continue;
            }
            LineFlow::Continue => {
                if let Some(answer) = answer_only {
                    return Ok(TaskOutcome::done(answer));
                }
            }
        }
        if let Err(e) = stream_res {
            if !had_history {
                return Ok(TaskOutcome::failed(format!("模型服务出错：{}", e.0)));
            }
            // Some commands ran before the stream broke; report the failure rather than looping blindly.
            return Ok(TaskOutcome::failed(format!("模型服务在规划中途出错：{}", e.0)));
        }
        if history.len() == 0 && !prose_aborted {
            return Ok(TaskOutcome::failed("没有得到可执行的步骤，请换个说法再试。"));
        }
    }
}

/// Serialize an instant command back into canonical command syntax so it flows through the same pipeline.
fn command_to_line(cmd: &Command) -> String {
    match cmd {
        Command::Scroll { x, y, dx, dy } => format!("scroll {x} {y} {dx} {dy}"),
        Command::Press { keys } => format!("press {}", keys.join("+")),
        Command::Click { x, y, button, count } => {
            let b = match button { MouseButton::Left => "left", MouseButton::Right => "right", MouseButton::Middle => "middle" };
            format!("click {x} {y} {b} x{count}")
        }
        Command::Double { x, y } => format!("double {x} {y}"),
        Command::Type { text } => format!("type \"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")),
        Command::Open { target } => format!("open \"{}\"", target.replace('"', "\\\"")),
        other => other.label(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::test_support::*;
    use crate::core::CoreDeps;
    use crate::config::AppConfig;
    use crate::secrets::MemoryStore;
    use crate::store::Store as SqlStore;
    use qingluo_platform::{MockPlatform, Platform};

    fn press_send_backend() -> Arc<ScriptedBackend> {
        ScriptedBackend::new(vec![vec!["press #1".into()], vec!["done \"消息已发送\"".into()]])
    }

    #[tokio::test]
    async fn flagship_confirm_cancel_blocks_send() {
        let backend = press_send_backend();
        let (core, platform, store, _dir) = test_core_with(Mode::Background, backend, |_| {});
        let mut rx = core.subscribe();
        let task = core.submit_task("给文件传输助手发消息说下午开会", "text").unwrap();
        let req = match wait_for(&mut rx, |e| matches!(e, CoreEvent::ConfirmRequest { .. }), 2000).await {
            Some(CoreEvent::ConfirmRequest { request }) => request,
            other => panic!("expected confirm, got {other:?}"),
        };
        assert_eq!(req.title, "发送前确认");
        assert_eq!(req.category, "send");
        assert!(req.detail.contains("发送"));
        assert!(core.confirm(&req.id, false, None));
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 2000).await.unwrap();
        assert_eq!(status, TaskStatus::Stopped);
        assert!(summary.contains("发送前确认") && summary.contains("未执行"), "{summary}");
        assert!(!platform.calls().iter().any(|c| c.starts_with("ax_press")), "must not press after cancel: {:?}", platform.calls());
        let saved = store.get_task(&task.id).unwrap();
        assert_eq!(saved.status, TaskStatus::Stopped);
        assert!(saved.steps.iter().any(|s| s.kind == StepKind::Confirm && s.status == StepStatus::Cancelled));
        assert!(!core.confirm(&req.id, true, None), "stale confirmation ids must be rejected");
    }

    #[tokio::test]
    async fn flagship_confirm_now_executes_then_task_completes() {
        let backend = press_send_backend();
        let (core, platform, _store, _dir) = test_core_with(Mode::Background, backend, |_| {});
        let mut rx = core.subscribe();
        let task = core.submit_task("给文件传输助手发消息说下午开会", "text").unwrap();
        let req = match wait_for(&mut rx, |e| matches!(e, CoreEvent::ConfirmRequest { .. }), 2000).await {
            Some(CoreEvent::ConfirmRequest { request }) => request,
            other => panic!("{other:?}"),
        };
        assert!(core.confirm(&req.id, true, None));
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 3000).await.unwrap();
        assert_eq!(status, TaskStatus::Done);
        assert_eq!(summary, "消息已发送");
        assert!(platform.calls().iter().any(|c| c == "ax_press:微信:#1:发送(S)"), "{:?}", platform.calls());
        assert!(store_done(&core, &task.id));
    }

    struct SlowTailBackend;
    impl crate::providers::ChatBackend for SlowTailBackend {
        fn stream_chat<'a>(&'a self, _req: crate::providers::ChatRequest, tx: tokio::sync::mpsc::UnboundedSender<crate::providers::StreamEvent>) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), crate::providers::ProviderError>> + Send + 'a>> {
            Box::pin(async move {
                let _ = tx.send(crate::providers::StreamEvent::Delta("done \"好了\"\n".into()));
                tokio::time::sleep(Duration::from_secs(10)).await;
                let _ = tx.send(crate::providers::StreamEvent::Done);
                Ok(())
            })
        }
        fn complete<'a>(&'a self, _req: crate::providers::ChatRequest) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, crate::providers::ProviderError>> + Send + 'a>> {
            Box::pin(async { Ok("{}".into()) })
        }
        fn name(&self) -> String { "slow-tail".into() }
    }

    #[tokio::test]
    async fn opened_url_waits_for_browser_to_become_target() {
        let backend = ScriptedBackend::new(vec![vec!["open \"https://example.com\"".into()], vec!["say \"已查看\"".into()]]);
        let (core, platform, _store, _dir) = test_core_with(Mode::Background, backend.clone(), |_| {});
        let wechat = AppTarget { app_name: "微信".into(), pid: 4321, start_time: 1, title: "微信".into(), window_id: Some(1), exe: None };
        let chrome = AppTarget { app_name: "Google Chrome".into(), pid: 6262, start_time: 1, title: "Example".into(), window_id: Some(2), exe: None };
        *platform.active.lock().unwrap() = Some(wechat);
        *platform.targets.lock().unwrap() = vec![];
        let p = platform.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            *p.active.lock().unwrap() = Some(chrome.clone());
            p.targets.lock().unwrap().push(chrome);
        });
        let mut rx = core.subscribe();
        let task = core.submit_task("打开网页看看并回答", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 2500).await.unwrap();
        assert_eq!(status, TaskStatus::Done, "{summary}");
        let reqs = backend.requests();
        assert_eq!(reqs.len(), 2, "{reqs:?}");
        assert!(reqs[1].user_text.contains("目标应用：Google Chrome"), "second turn should wait for the opened URL's browser: {}", reqs[1].user_text);
    }

    #[tokio::test]
    async fn opened_app_becomes_target_even_when_window_appears_later() {
        let backend = ScriptedBackend::new(vec![vec!["open \"计算器\"".into()], vec!["say \"已打开\"".into()]]);
        let (core, platform, _store, _dir) = test_core_with(Mode::Background, backend.clone(), |_| {});
        let wechat = AppTarget { app_name: "微信".into(), pid: 4321, start_time: 1, title: "微信".into(), window_id: Some(1), exe: None };
        *platform.active.lock().unwrap() = Some(wechat.clone());
        *platform.targets.lock().unwrap() = vec![wechat];
        let p = platform.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            p.targets.lock().unwrap().push(AppTarget { app_name: "Calculator".into(), pid: 5151, start_time: 1, title: "Calculator".into(), window_id: Some(2), exe: None });
        });
        let mut rx = core.subscribe();
        let task = core.submit_task("用计算器算 1+1", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 2500).await.unwrap();
        assert_eq!(status, TaskStatus::Done, "{summary}");
        let reqs = backend.requests();
        assert_eq!(reqs.len(), 2, "{reqs:?}");
        assert!(reqs[1].user_text.contains("目标应用：Calculator"), "second turn should target the opened Calculator, not the previous app: {}", reqs[1].user_text);
    }

    #[tokio::test]
    async fn answer_only_say_finishes_without_extra_model_turns() {
        let backend = ScriptedBackend::new(vec![vec!["say \"这是最终回答\"".into()], vec!["done \"不应再调用模型\"".into()]]);
        let (core, _platform, _store, _dir) = test_core_with(Mode::Background, backend.clone(), |_| {});
        let mut rx = core.subscribe();
        let task = core.submit_task("告诉我当前情况", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 1500).await.unwrap();
        assert_eq!(status, TaskStatus::Done);
        assert_eq!(summary, "这是最终回答");
        assert_eq!(backend.requests().len(), 1, "answer-only turn must end the task without another model call");
    }

    #[tokio::test]
    async fn draw_only_turn_finishes_without_extra_model_turns() {
        let backend = ScriptedBackend::new(vec![
            vec!["circle 500 500 150 \"脸\"".into(), "arrow 400 530 600 530 \"嘴\"".into()],
            vec!["done \"不应再调用模型\"".into()],
        ]);
        let (core, _platform, _store, _dir) = test_core_with(Mode::Background, backend.clone(), |_| {});
        let mut rx = core.subscribe();
        let task = core.submit_task("在屏幕上画一个笑脸", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 1500).await.unwrap();
        assert_eq!(status, TaskStatus::Done);
        assert!(summary.contains("标注"), "{summary}");
        assert_eq!(backend.requests().len(), 1, "draw-only turn must end the task without another model call");
    }

    #[tokio::test]
    async fn done_returns_without_waiting_for_trailing_stream() {
        let (core, _platform, _store, _dir) = test_core_with(Mode::Background, Arc::new(SlowTailBackend), |_| {});
        let mut rx = core.subscribe();
        let task = core.submit_task("算一下 2 加 3", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 1500).await.unwrap();
        assert_eq!(status, TaskStatus::Done);
        assert_eq!(summary, "好了");
    }

    #[tokio::test]
    async fn first_planner_turn_reuses_initial_capture() {
        let backend = ScriptedBackend::new(vec![vec!["done \"好了\"".into()]]);
        let (core, platform, _store, _dir) = test_core_with(Mode::Background, backend, |_| {});
        let mut rx = core.subscribe();
        let task = core.submit_task("算一下 2 加 3", "text").unwrap();
        let (status, _summary) = wait_task_finished(&mut rx, &task.id, 2000).await.unwrap();
        assert_eq!(status, TaskStatus::Done);
        let captures = platform.calls().iter().filter(|c| c.starts_with("capture")).count();
        assert_eq!(captures, 1, "first planner turn should reuse the initial capture: {:?}", platform.calls());
    }

    fn store_done(core: &Arc<CoreInner>, task_id: &str) -> bool {
        core.store.get_task(task_id).map(|t| t.status == TaskStatus::Done && !t.steps.is_empty()).unwrap_or(false)
    }

    #[tokio::test]
    async fn confirm_timeout_does_not_execute() {
        let backend = ScriptedBackend::new(vec![vec!["press #1".into()], vec!["done \"x\"".into()]]);
        let (core, platform, _store, _dir) = test_core_with(Mode::Background, backend, |c| c.confirm_timeout_s = 1);
        let mut rx = core.subscribe();
        let task = core.submit_task("帮我把消息发出去", "text").unwrap();
        let _ = wait_for(&mut rx, |e| matches!(e, CoreEvent::ConfirmRequest { .. }), 2000).await.unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 4000).await.unwrap();
        assert_eq!(status, TaskStatus::Stopped);
        assert!(summary.contains("超时"), "{summary}");
        assert!(!platform.calls().iter().any(|c| c.starts_with("ax_press")), "{:?}", platform.calls());
    }

    #[tokio::test]
    async fn without_key_core_falls_back_to_offline_demo_in_dry_run() {
        let dir = std::env::temp_dir().join(format!("qingluo-demo-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let platform = Arc::new(MockPlatform::demo());
        let mut cfg = AppConfig::default();
        cfg.mode = Mode::Background; // demo must override this to DryRun
        cfg.planner.provider = "bailian".into(); // needs a key, none is saved
        let deps = CoreDeps { config: cfg, config_path: dir.join("config.json"), store: Arc::new(SqlStore::open(&dir.join("db.sqlite")).unwrap()), secrets: Arc::new(MemoryStore::new()), platform: platform.clone(), data_dir: dir.clone(), backend_override: None };
        let core = CoreInner::new(deps).unwrap();
        let mut rx = core.subscribe();
        let task = core.submit_task("给文件传输助手发消息说下午开会", "text").unwrap();
        assert_eq!(task.mode, Mode::DryRun);
        let req = match wait_for(&mut rx, |e| matches!(e, CoreEvent::ConfirmRequest { .. }), 3000).await {
            Some(CoreEvent::ConfirmRequest { request }) => request,
            other => panic!("expected confirm from demo script, got {other:?}"),
        };
        assert_eq!(req.title, "发送前确认");
        core.confirm(&req.id, true, None);
        let (status, _summary) = wait_task_finished(&mut rx, &task.id, 3000).await.unwrap();
        assert_eq!(status, TaskStatus::Done);
        assert!(platform.calls().iter().all(|c| c.starts_with("capture") || c.starts_with("ax_elements") || c == "ocr"), "demo must not act: {:?}", platform.calls());
    }

    #[tokio::test]
    async fn instant_scroll_runs_without_model_in_background() {
        let backend = ScriptedBackend::new(vec![vec!["done \"不应该走到模型\"".into()]]);
        let (core, platform, _store, _dir) = test_core_with(Mode::Background, backend.clone(), |_| {});
        let mut rx = core.subscribe();
        let task = core.submit_task("往下滚一屏", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 2000).await.unwrap();
        assert_eq!(status, TaskStatus::Done);
        assert!(summary.contains("向下滚动"), "{summary}");
        assert!(backend.requests().is_empty(), "instant command must not call the model");
        assert!(platform.calls().iter().any(|c| c.starts_with("scroll:Background")), "{:?}", platform.calls());
        let saved = core.store.get_task(&task.id).unwrap();
        assert!(saved.steps.iter().any(|s| s.text.contains("识别为快捷指令")));
    }

    #[tokio::test]
    async fn guide_mode_refuses_acting_commands_at_safety_gate() {
        let backend = ScriptedBackend::new(vec![vec!["click 100 100".into(), "done \"不该到这里\"".into()]]);
        let (core, platform, _store, _dir) = test_core_with(Mode::Guide, backend, |_| {});
        let mut rx = core.subscribe();
        let task = core.submit_task("随便点点", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 2000).await.unwrap();
        assert_eq!(status, TaskStatus::Stopped);
        assert!(summary.contains("教学"), "{summary}");
        assert!(!platform.calls().iter().any(|c| c.starts_with("drive:") || c.starts_with("ax_press")), "{:?}", platform.calls());
    }

    #[tokio::test]
    async fn drive_mode_user_input_cancels_and_releases_held_keys() {
        let backend = ScriptedBackend::new(vec![vec!["hold shift".into(), "wait 5000".into(), "done \"x\"".into()]]);
        let (core, platform, _store, _dir) = test_core_with(Mode::Drive, backend, |_| {});
        let mut rx = core.subscribe();
        let task = core.submit_task("按住 Shift 等一会儿", "text").unwrap();
        // Wait until Shift is held.
        for _ in 0..50 {
            if platform.calls().iter().any(|c| c == "key:Down:shift") { break; }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(platform.calls().iter().any(|c| c == "key:Down:shift"), "{:?}", platform.calls());
        core.handle_user_input(&UserInput { kind: "key".into(), at_ms: 0, agent: false });
        let (status, _summary) = wait_task_finished(&mut rx, &task.id, 2000).await.unwrap();
        assert_eq!(status, TaskStatus::Stopped);
        assert!(platform.calls().iter().any(|c| c == "key:Up:shift"), "held keys must be released: {:?}", platform.calls());
        // Agent-marked input never cancels.
        let backend2 = ScriptedBackend::new(vec![vec!["wait 50".into(), "done \"完成\"".into()]]);
        let (core2, _p2, _s2, _d2) = test_core_with(Mode::DryRun, backend2, |_| {});
        let mut rx2 = core2.subscribe();
        let t2 = core2.submit_task("看看", "text").unwrap();
        core2.handle_user_input(&UserInput { kind: "key".into(), at_ms: 0, agent: true });
        let (st2, sum2) = wait_task_finished(&mut rx2, &t2.id, 2000).await.unwrap();
        assert_eq!(st2, TaskStatus::Done);
        assert_eq!(sum2, "完成");
    }

    #[tokio::test]
    async fn background_mode_ignores_user_input_but_does_not_move_pointer() {
        let backend = ScriptedBackend::new(vec![vec!["wait 200".into(), "move 50 60".into(), "click 10 20".into(), "done \"好了\"".into()]]);
        let (core, platform, _store, _dir) = test_core_with(Mode::Background, backend, |_| {});
        let mut rx = core.subscribe();
        let task = core.submit_task("把当前的内容处理一下", "text").unwrap();
        core.handle_user_input(&UserInput { kind: "mouse".into(), at_ms: 0, agent: false });
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 3000).await.unwrap();
        assert_eq!(status, TaskStatus::Done);
        assert_eq!(summary, "好了");
        assert!(!platform.calls().iter().any(|c| c.starts_with("drive:")), "background must not drive the pointer: {:?}", platform.calls());
        assert!(platform.calls().iter().any(|c| c.contains("click:Background")), "{:?}", platform.calls());
    }

    #[tokio::test]
    async fn text_only_model_receives_ocr_text_and_no_image() {
        let backend = ScriptedBackend::new(vec![vec!["done \"看完了\"".into()]]);
        let (core, _platform, _store, _dir) = test_core_with(Mode::Background, backend.clone(), |c| c.planner.vision_override = Some(false));
        let mut rx = core.subscribe();
        let task = core.submit_task("看看屏幕上有什么", "text").unwrap();
        let (status, _) = wait_task_finished(&mut rx, &task.id, 2000).await.unwrap();
        assert_eq!(status, TaskStatus::Done);
        let reqs = backend.requests();
        assert_eq!(reqs.len(), 1);
        assert!(reqs[0].images.is_empty(), "text-only model must not receive images");
        assert!(reqs[0].user_text.contains("画面 OCR 文本"));
        assert!(reqs[0].user_text.contains("文件传输助手"));
        assert!(reqs[0].system.as_deref().unwrap_or("").contains("看不到截图"));
    }

    #[tokio::test]
    async fn vision_model_receives_image_and_not_ocr_block() {
        let backend = ScriptedBackend::new(vec![vec!["done \"看完了\"".into()]]);
        let (core, _platform, _store, _dir) = test_core_with(Mode::Background, backend.clone(), |c| c.planner.vision_override = Some(true));
        let mut rx = core.subscribe();
        let task = core.submit_task("看看屏幕上有什么", "text").unwrap();
        let _ = wait_task_finished(&mut rx, &task.id, 2000).await.unwrap();
        let reqs = backend.requests();
        assert_eq!(reqs[0].images.len(), 1);
        assert!(!reqs[0].user_text.contains("画面 OCR 文本"));
    }

    #[tokio::test]
    async fn private_mode_refuses_to_start_when_target_app_is_not_running() {
        let (core, _platform, _store, _dir) = test_core_with(Mode::Background, ScriptedBackend::new(vec![]), |c| {
            c.privacy_mode = PrivacyMode::Private;
            c.private_app = Some("不存在的应用".into());
        });
        let err = core.submit_task("帮我看看", "text").unwrap_err();
        assert!(err.contains("没有在运行"), "{err}");
        assert!(!core.is_task_active());
    }

    #[tokio::test]
    async fn private_mode_capture_failure_does_not_fall_back_to_whole_screen() {
        struct FailCapture(MockPlatform);
        impl Platform for FailCapture {
            fn os(&self) -> OsKind { self.0.os() }
            fn capture(&self, req: &CaptureRequest) -> PlatformResult<Frame> {
                if req.private_target.is_some() { Err(PlatformError::new("窗口无法截取")) } else { self.0.capture(req) }
            }
            fn displays(&self) -> PlatformResult<Vec<DisplayInfo>> { self.0.displays() }
            fn screen_size(&self) -> PlatformResult<(u32, u32)> { self.0.screen_size() }
            fn cursor_position(&self) -> PlatformResult<(i32, i32)> { self.0.cursor_position() }
            fn list_targets(&self) -> PlatformResult<Vec<AppTarget>> { self.0.list_targets() }
            fn active_target(&self) -> PlatformResult<Option<AppTarget>> { self.0.active_target() }
            fn ax_elements(&self, t: &AppTarget) -> PlatformResult<Vec<AxElement>> { self.0.ax_elements(t) }
            fn ax_press(&self, t: &AppTarget, e: &AxElement) -> PlatformResult<()> { self.0.ax_press(t, e) }
            fn ax_focus(&self, t: &AppTarget, e: &AxElement) -> PlatformResult<()> { self.0.ax_focus(t, e) }
            fn ax_set_text(&self, t: &AppTarget, e: &AxElement, x: &str) -> PlatformResult<()> { self.0.ax_set_text(t, e, x) }
            fn drive(&self, a: &DriveAction) -> PlatformResult<()> { self.0.drive(a) }
            fn mouse_button(&self, b: MouseButton, d: bool) -> PlatformResult<()> { self.0.mouse_button(b, d) }
            fn key(&self, k: &[String], p: KeyPhase) -> PlatformResult<()> { self.0.key(k, p) }
            fn background_key(&self, k: &[String], t: &AppTarget) -> PlatformResult<()> { self.0.background_key(k, t) }
            fn type_text(&self, x: &str, m: InputMode, t: Option<&AppTarget>) -> PlatformResult<()> { self.0.type_text(x, m, t) }
            fn click_at(&self, x: i32, y: i32, b: MouseButton, c: u8, m: InputMode, t: Option<&AppTarget>) -> PlatformResult<()> { self.0.click_at(x, y, b, c, m, t) }
            fn scroll_at(&self, x: i32, y: i32, dx: i32, dy: i32, m: InputMode, t: Option<&AppTarget>) -> PlatformResult<()> { self.0.scroll_at(x, y, dx, dy, m, t) }
            fn clipboard_get(&self) -> PlatformResult<String> { self.0.clipboard_get() }
            fn clipboard_set(&self, x: &str) -> PlatformResult<()> { self.0.clipboard_set(x) }
            fn ocr(&self, f: &Frame) -> PlatformResult<Vec<OcrLine>> { self.0.ocr(f) }
            fn permissions(&self) -> Permissions { self.0.permissions() }
            fn open_permission_settings(&self, k: PermissionKind) -> PlatformResult<()> { self.0.open_permission_settings(k) }
            fn open_target(&self, t: &str, b: bool) -> PlatformResult<OpenedTarget> { self.0.open_target(t, b) }
            fn secure_focus(&self, t: Option<&AppTarget>) -> bool { self.0.secure_focus(t) }
            fn reveal_in_folder(&self, p: &str) -> PlatformResult<()> { self.0.reveal_in_folder(p) }
        }
        let mock = Arc::new(MockPlatform::demo());
        let platform: Arc<dyn Platform> = Arc::new(FailCapture(MockPlatform::demo()));
        let dir = std::env::temp_dir().join(format!("qingluo-priv-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = AppConfig::default();
        cfg.mode = Mode::DryRun;
        cfg.privacy_mode = PrivacyMode::Private;
        cfg.private_app = Some("微信".into());
        cfg.planner.provider = "custom".into();
        cfg.planner.base_url = "http://override.invalid/v1".into();
        cfg.planner.model = "m".into();
        let deps = CoreDeps { config: cfg, config_path: dir.join("config.json"), store: Arc::new(SqlStore::open(&dir.join("db.sqlite")).unwrap()), secrets: Arc::new(MemoryStore::new()), platform, data_dir: dir.clone(), backend_override: Some(ScriptedBackend::new(vec![vec!["done \"x\"".into()]])) };
        let core = CoreInner::new(deps).unwrap();
        let mut rx = core.subscribe();
        let task = core.submit_task("看看微信", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 2000).await.unwrap();
        assert_eq!(status, TaskStatus::Failed);
        assert!(summary.contains("无法查看") && summary.contains("微信"), "{summary}");
        let _ = mock;
    }

    #[tokio::test]
    async fn max_turns_stops_runaway_planner() {
        let backend = ScriptedBackend::new(vec![vec!["wait 1".into()]]);
        let (core, _platform, _store, _dir) = test_core_with(Mode::Background, backend, |c| c.max_turns = 2);
        let mut rx = core.subscribe();
        let task = core.submit_task("一直等下去", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 2000).await.unwrap();
        assert_eq!(status, TaskStatus::Stopped);
        assert!(summary.contains("最大轮数"), "{summary}");
    }

    #[tokio::test]
    async fn provider_error_marks_task_failed_with_chinese_message() {
        struct Failing;
        impl crate::providers::ChatBackend for Failing {
            fn stream_chat<'a>(&'a self, _req: ChatRequest, _tx: tokio::sync::mpsc::UnboundedSender<crate::providers::StreamEvent>) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), crate::providers::ProviderError>> + Send + 'a>> {
                Box::pin(async { Err(crate::providers::ProviderError::new("密钥无效或已过期（HTTP 401）")) })
            }
            fn complete<'a>(&'a self, _req: ChatRequest) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, crate::providers::ProviderError>> + Send + 'a>> {
                Box::pin(async { Err(crate::providers::ProviderError::new("down")) })
            }
            fn name(&self) -> String { "failing".into() }
        }
        let (core, _platform, _store, _dir) = test_core_with(Mode::Background, Arc::new(Failing), |_| {});
        let mut rx = core.subscribe();
        let task = core.submit_task("帮我在屏幕上找一下设置入口", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 2000).await.unwrap();
        assert_eq!(status, TaskStatus::Failed);
        assert!(summary.contains("模型服务出错") && summary.contains("401"), "{summary}");
    }

    #[tokio::test]
    async fn background_task_never_targets_qingluo_itself() {
        let backend = ScriptedBackend::new(vec![vec!["click 10 20".into()], vec!["done \"好了\"".into()]]);
        let (core, platform, _store, _dir) = test_core_with(Mode::Background, backend, |_| {});
        let me = AppTarget { app_name: "轻落".into(), pid: std::process::id(), start_time: 0, title: "轻落".into(), window_id: Some(9), exe: None };
        let wx = AppTarget { app_name: "微信".into(), pid: 4321, start_time: 1, title: "微信".into(), window_id: Some(1), exe: Some("WeChat".into()) };
        *platform.active.lock().unwrap() = Some(me);
        *platform.targets.lock().unwrap() = vec![wx];
        let mut rx = core.subscribe();
        let task = core.submit_task("点击一下", "text").unwrap();
        assert_eq!(task.target_app.as_deref(), Some("微信"), "主窗口聚焦时应回退到背后的应用");
        let (status, _summary) = wait_task_finished(&mut rx, &task.id, 2000).await.unwrap();
        assert_eq!(status, TaskStatus::Done);
        let calls = platform.calls();
        assert!(calls.iter().any(|c| c == "click:Background:10,20:Leftx1:微信"), "点击应发给背后的应用：{calls:?}");
        assert!(!calls.iter().any(|c| c.contains("轻落")), "绝不能把轻落自己当成操作目标：{calls:?}");
        assert!(calls.iter().any(|c| c == "capture:private:微信:4321"), "后台模式应截取目标应用窗口：{calls:?}");
        assert!(!calls.iter().any(|c| c == "capture:whole"), "后台模式不应拿整屏（会被轻落窗口挡住）：{calls:?}");
    }

    #[tokio::test]
    async fn background_open_brings_app_to_front_so_next_turn_uses_it() {
        let backend = ScriptedBackend::new(vec![vec!["open \"https://www.xiaohongshu.com\"".into()], vec!["done \"好了\"".into()]]);
        let (core, platform, _store, _dir) = test_core_with(Mode::Background, backend.clone(), |_| {});
        let mut rx = core.subscribe();
        let task = core.submit_task("把小红书网页打开", "text").unwrap();
        let (status, _summary) = wait_task_finished(&mut rx, &task.id, 5000).await.unwrap();
        assert_eq!(status, TaskStatus::Done);
        assert!(platform.calls().iter().any(|c| c == "open:fg:https://www.xiaohongshu.com"), "后台模式打开网址/应用也要让窗口显示出来：{:?}", platform.calls());
        assert_eq!(backend.requests().len(), 2);
    }

    struct StallingBackend;
    impl crate::providers::ChatBackend for StallingBackend {
        fn stream_chat<'a>(&'a self, _req: ChatRequest, tx: tokio::sync::mpsc::UnboundedSender<crate::providers::StreamEvent>) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), crate::providers::ProviderError>> + Send + 'a>> {
            Box::pin(async move {
                let _ = tx.send(crate::providers::StreamEvent::Delta("wait 60000\n".into()));
                tokio::time::sleep(Duration::from_secs(3600)).await;
                Ok(())
            })
        }
        fn complete<'a>(&'a self, _req: ChatRequest) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, crate::providers::ProviderError>> + Send + 'a>> {
            Box::pin(async { Ok("{}".into()) })
        }
        fn name(&self) -> String { "卡住的模型".into() }
    }

    #[tokio::test]
    async fn max_seconds_is_enforced_while_model_or_command_is_still_running() {
        let (core, _platform, _store, _dir) = test_core_with(Mode::Background, Arc::new(StallingBackend), |c| c.max_seconds = 1);
        let mut rx = core.subscribe();
        let task = core.submit_task("帮我看看这个页面接下来该怎么做", "text").unwrap();
        let finished = tokio::time::timeout(Duration::from_millis(3500), wait_task_finished(&mut rx, &task.id, 3500)).await;
        let Some(Some((status, summary))) = finished.ok() else { panic!("任务没有在超时后及时结束"); };
        assert_eq!(status, TaskStatus::Stopped);
        assert!(summary.contains("最长运行时间"), "{summary}");
    }

    #[tokio::test]
    async fn repeated_waits_prompt_the_planner_to_stop_waiting() {
        let backend = ScriptedBackend::new(vec![vec!["wait 1".into()], vec!["wait 1".into()], vec!["wait 1".into()], vec!["done \"好了\"".into()]]);
        let (core, _platform, _store, _dir) = test_core_with(Mode::Background, backend.clone(), |_| {});
        let mut rx = core.subscribe();
        let task = core.submit_task("看看屏幕上有什么", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 3000).await.unwrap();
        assert_eq!(status, TaskStatus::Done);
        assert_eq!(summary, "好了");
        let reqs = backend.requests();
        assert_eq!(reqs.len(), 4);
        assert!(!reqs[1].user_text.contains("连续等待"), "第一次等待不需要提醒：{}", reqs[1].user_text);
        assert!(reqs[2].user_text.contains("连续等待"), "连续等待应在下一轮明确提醒模型：{}", reqs[2].user_text);
    }

    #[tokio::test]
    async fn endless_waiting_stops_instead_of_burning_turns() {
        let backend = ScriptedBackend::new(vec![vec!["wait 1".into()]]);
        let (core, _platform, _store, _dir) = test_core_with(Mode::Background, backend.clone(), |c| c.max_turns = 12);
        let mut rx = core.subscribe();
        let task = core.submit_task("看看屏幕上有什么", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 3000).await.unwrap();
        assert_eq!(status, TaskStatus::Stopped);
        assert!(summary.contains("连续等待"), "{summary}");
        assert_eq!(backend.requests().len(), 6, "不应无限等待耗尽全部轮数");
    }

    #[tokio::test]
    async fn repeated_actions_without_visible_change_stop_early() {
        let backend = ScriptedBackend::new(vec![vec!["click 10 20".into()]]);
        let (core, _platform, _store, _dir) = test_core_with(Mode::Background, backend.clone(), |c| c.max_turns = 12);
        let mut rx = core.subscribe();
        let task = core.submit_task("整理一下页面内容", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 3000).await.unwrap();
        assert_eq!(status, TaskStatus::Stopped);
        assert!(summary.contains("画面都没有变化"), "{summary}");
        let reqs = backend.requests();
        assert!(reqs.len() <= 5, "应在耗尽全部轮数前停止：{}", reqs.len());
        assert!(reqs.iter().any(|r| r.user_text.contains("连续 2 次操作后截图完全没有变化")), "应明确提醒模型操作未生效：{reqs:?}");
    }

    #[tokio::test]
    async fn changing_frames_reset_no_progress_guard() {
        let backend = ScriptedBackend::new(vec![
            vec!["click 10 20".into()],
            vec!["click 30 40".into()],
            vec!["click 50 60".into()],
            vec!["click 70 80".into()],
            vec!["click 90 100".into()],
            vec!["say \"已完成\"".into()],
        ]);
        let (core, platform, _store, _dir) = test_core_with(Mode::Background, backend.clone(), |c| c.max_turns = 12);
        platform.frames.lock().unwrap().clear();
        for i in 0..8u8 {
            let mut f = qingluo_platform::mock::mock_frame();
            f.jpeg = vec![0xff, 0xd8, i, 0xd9];
            platform.push_frame(f);
        }
        let mut rx = core.subscribe();
        let task = core.submit_task("依次点几个地方", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 3000).await.unwrap();
        assert_eq!(status, TaskStatus::Done);
        assert_eq!(summary, "已完成");
        assert_eq!(backend.requests().len(), 6);
    }

    #[tokio::test]
    async fn guide_mode_does_not_run_instant_acting_commands() {
        let backend = ScriptedBackend::new(vec![vec!["done \"教学说明\"".into()]]);
        let (core, platform, _store, _dir) = test_core_with(Mode::Guide, backend.clone(), |_| {});
        let mut rx = core.subscribe();
        let task = core.submit_task("往下滚一屏", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 2000).await.unwrap();
        assert_eq!(status, TaskStatus::Done);
        assert_eq!(summary, "教学说明");
        assert_eq!(backend.requests().len(), 1, "教学模式下应交给模型讲解，而不是执行快捷指令");
        assert!(!platform.calls().iter().any(|c| c.starts_with("scroll:")), "{:?}", platform.calls());
    }

    #[tokio::test]
    async fn missing_accessibility_permission_fails_fast_without_triggering_system_prompts() {
        let backend = ScriptedBackend::new(vec![vec!["click 10 20".into(), "done \"x\"".into()]]);
        let (core, platform, _store, _dir) = test_core_with(Mode::Background, backend.clone(), |_| {});
        platform.perms.lock().unwrap().accessibility = false;
        let mut rx = core.subscribe();
        let task = core.submit_task("帮我点一下当前页面上的按钮", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 2000).await.unwrap();
        assert_eq!(status, TaskStatus::Stopped);
        assert!(summary.contains("辅助功能") && summary.contains("系统设置"), "{summary}");
        assert!(!platform.calls().iter().any(|c| c.starts_with("click:") || c.starts_with("drive:") || c.starts_with("bg_key:") || c.starts_with("type:")), "没有权限时不应向系统发送点击/输入事件（会反复触发系统弹窗）：{:?}", platform.calls());
    }

    #[tokio::test]
    async fn vision_model_skips_system_ocr() {
        let backend = ScriptedBackend::new(vec![vec!["done \"看完了\"".into()]]);
        let (core, platform, _store, _dir) = test_core_with(Mode::Background, backend, |c| c.planner.vision_override = Some(true));
        let mut rx = core.subscribe();
        let task = core.submit_task("看看屏幕上有什么", "text").unwrap();
        let _ = wait_task_finished(&mut rx, &task.id, 2000).await.unwrap();
        assert!(!platform.calls().iter().any(|c| c == "ocr"), "视觉模型不需要 OCR：{:?}", platform.calls());
    }

    #[tokio::test]
    async fn text_only_model_still_uses_system_ocr() {
        let backend = ScriptedBackend::new(vec![vec!["done \"看完了\"".into()]]);
        let (core, platform, _store, _dir) = test_core_with(Mode::Background, backend, |c| c.planner.vision_override = Some(false));
        let mut rx = core.subscribe();
        let task = core.submit_task("看看屏幕上有什么", "text").unwrap();
        let _ = wait_task_finished(&mut rx, &task.id, 2000).await.unwrap();
        assert!(platform.calls().iter().any(|c| c == "ocr"), "纯文本模型需要 OCR：{:?}", platform.calls());
    }
}
