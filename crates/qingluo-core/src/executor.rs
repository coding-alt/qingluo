use crate::commands::Command;
use crate::types::*;
use qingluo_platform::scale::frame_to_screen;
use qingluo_platform::Platform;
use std::sync::Mutex;
use tokio::sync::broadcast;

#[derive(Debug, Clone)]
pub struct ExecError {
    pub message: String,
    pub denied: bool,
}

impl ExecError {
    pub fn new(m: impl Into<String>) -> Self { Self { message: m.into(), denied: false } }
    pub fn denied(m: impl Into<String>) -> Self { Self { message: m.into(), denied: true } }
}
impl std::fmt::Display for ExecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "{}", self.message) }
}

#[derive(Debug, Clone, Default)]
pub struct ExecOutcome {
    pub observed_via: String,
    pub detail: String,
    pub answer: Option<String>,
}

pub struct ExecCtx<'a> {
    pub mode: Mode,
    pub platform: &'a dyn Platform,
    pub task_id: &'a str,
    pub target: Option<&'a AppTarget>,
    pub frame: Option<&'a Frame>,
    pub elements: &'a [AxElement],
    pub events: &'a broadcast::Sender<CoreEvent>,
    pub held_keys: &'a Mutex<Vec<String>>,
    pub held_mouse: &'a Mutex<Vec<MouseButton>>,
}

fn emit(ctx: &ExecCtx, ev: CoreEvent) { let _ = ctx.events.send(ev); }

fn frame_to_screen_xy(ctx: &ExecCtx, x: f64, y: f64) -> (i32, i32) {
    if let Some(f) = ctx.frame {
        if f.width > 0 && f.height > 0 {
            let (sx, sy) = frame_to_screen(x, y, f.width, f.height, f.display_origin, f.display_size);
            return (sx.round() as i32, sy.round() as i32);
        }
    }
    (x.round() as i32, y.round() as i32)
}

fn find_element<'a>(ctx: &'a ExecCtx, n: u32) -> Result<&'a AxElement, ExecError> {
    ctx.elements.iter().find(|e| e.index == n).ok_or_else(|| ExecError::new(format!("元素 #{n} 不存在，界面可能已经变化，请重新观察后再试。")))
}

fn element_at<'a>(ctx: &'a ExecCtx, x: f64, y: f64) -> Option<&'a AxElement> {
    ctx.elements.iter().find(|e| !e.secure && e.enabled && e.frame.map(|f| x >= f[0] && x <= f[0] + f[2] && y >= f[1] && y <= f[1] + f[3]).unwrap_or(false))
}

fn need_target<'a>(ctx: &'a ExecCtx) -> Result<&'a AppTarget, ExecError> {
    ctx.target.ok_or_else(|| ExecError::new("后台模式需要目标应用：请先打开要操作的应用，或在「设置 → 隐私」里选择私有模式目标应用。"))
}

pub fn element_center(el: &AxElement) -> Option<(f64, f64)> {
    let f = el.frame?;
    Some((f[0] + f[2] / 2.0, f[1] + f[3] / 2.0))
}

/// Fill in coordinates for draw commands that reference an accessibility element (#N).
pub fn resolve_draw(op: &DrawOp, elements: &[AxElement]) -> Result<DrawOp, ExecError> {
    let get = |n: u32| -> Result<&AxElement, ExecError> {
        elements.iter().find(|e| e.index == n).ok_or_else(|| ExecError::new(format!("元素 #{n} 不存在，无法绘制标记。")))
    };
    let rect = |n: u32| -> Result<[f64; 4], ExecError> {
        let e = get(n)?;
        e.frame.ok_or_else(|| ExecError::new(format!("元素 #{n} 没有位置信息，无法绘制标记。")))
    };
    Ok(match op {
        DrawOp::Box { element: Some(n), label, .. } => {
            if get(*n)?.secure { return Err(ExecError::new("出于隐私保护，不在密码框上绘制标记。")); }
            let f = rect(*n)?;
            DrawOp::Box { x: f[0], y: f[1], w: f[2], h: f[3], label: label.clone(), element: None }
        }
        DrawOp::Circle { element: Some(n), label, .. } => {
            if get(*n)?.secure { return Err(ExecError::new("出于隐私保护，不在密码框上绘制标记。")); }
            let f = rect(*n)?;
            DrawOp::Circle { x: f[0] + f[2] / 2.0, y: f[1] + f[3] / 2.0, r: (f[2].max(f[3]) / 2.0 * 0.9).max(8.0), label: label.clone(), element: None }
        }
        DrawOp::Ellipse { element: Some(n), label, .. } => {
            if get(*n)?.secure { return Err(ExecError::new("出于隐私保护，不在密码框上绘制标记。")); }
            let f = rect(*n)?;
            DrawOp::Ellipse { x: f[0], y: f[1], w: f[2], h: f[3], label: label.clone(), element: None }
        }
        DrawOp::Arrow { element: Some(n), label, .. } => {
            if get(*n)?.secure { return Err(ExecError::new("出于隐私保护，不在密码框上绘制标记。")); }
            let f = rect(*n)?;
            let (cx, cy) = (f[0] + f[2] / 2.0, f[1] + f[3] / 2.0);
            DrawOp::Arrow { x1: (cx - f[2] * 1.4).max(0.0), y1: (cy - f[3] * 1.2).max(0.0), x2: cx, y2: cy, label: label.clone(), element: None }
        }
        DrawOp::Step { k, element: Some(n), label, .. } => {
            if get(*n)?.secure { return Err(ExecError::new("出于隐私保护，不在密码框上绘制标记。")); }
            let f = rect(*n)?;
            DrawOp::Step { k: *k, x: f[0] + f[2] / 2.0, y: f[1] + f[3] / 2.0, label: label.clone(), element: None }
        }
        DrawOp::Label { element: Some(n), text, .. } => {
            if get(*n)?.secure { return Err(ExecError::new("出于隐私保护，不在密码框上绘制标记。")); }
            let f = rect(*n)?;
            DrawOp::Label { x: f[0], y: (f[1] - 28.0).max(0.0), text: text.clone(), element: None }
        }
        DrawOp::Card { element: Some(n), text, .. } => {
            if get(*n)?.secure { return Err(ExecError::new("出于隐私保护，不在密码框上绘制标记。")); }
            let f = rect(*n)?;
            DrawOp::Card { x: (f[0] + f[2] + 12.0).min(900.0), y: f[1], text: text.clone(), element: None }
        }
        DrawOp::Box { element: Some(_), .. } | DrawOp::Circle { element: Some(_), .. } | DrawOp::Ellipse { element: Some(_), .. } | DrawOp::Arrow { element: Some(_), .. } | DrawOp::Step { element: Some(_), .. } | DrawOp::Label { element: Some(_), .. } | DrawOp::Card { element: Some(_), .. } => unreachable!(),
        other => other.clone(),
    })
}

/// Execute one parsed command according to the current mode. Confirmation and safety checks
/// happen before this function is called.
fn ensure_in_frame(ctx: &ExecCtx, x: i32, y: i32) -> Result<(), ExecError> {
    if let Some(f) = ctx.frame {
        if f.width > 0 && f.height > 0 && (x < 0 || y < 0 || x >= f.width as i32 || y >= f.height as i32) {
            return Err(ExecError::new(format!("坐标 ({x}, {y}) 超出画面范围（{}x{}），请只在截图范围内选点，或使用元素编号 #N。", f.width, f.height)));
        }
    }
    Ok(())
}

pub fn execute(cmd: &Command, ctx: &ExecCtx) -> Result<ExecOutcome, ExecError> {
    let mode = ctx.mode;
    let dry = mode == Mode::DryRun;
    if mode == Mode::Guide && cmd.is_acting() {
        return Err(ExecError::denied("教学模式下不会执行任何操作，只能讲解、指向和标注。"));
    }
    let ok = |via: &str, detail: String| Ok(ExecOutcome { observed_via: via.into(), detail, answer: None });

    match cmd {
        Command::Move { x, y } => {
            ensure_in_frame(ctx, *x, *y)?;
            if dry { return ok("dry-run", format!("预演：将移动鼠标到 ({x}, {y})")); }
            match mode {
                Mode::Background => ok("noop", "后台模式不移动鼠标指针。".into()),
                Mode::Drive => {
                    let (sx, sy) = frame_to_screen_xy(ctx, *x as f64, *y as f64);
                    ctx.platform.drive(&DriveAction::MoveTo { x: sx, y: sy }).map_err(|e| ExecError::new(e.0))?;
                    ok("hid-events", format!("鼠标移动到 ({x}, {y})"))
                }
                _ => ok("dry-run", String::new()),
            }
        }
        Command::Click { x, y, button, count } => {
            ensure_in_frame(ctx, *x, *y)?;
            let label = format!("点击 ({x}, {y})");
            if dry { return ok("dry-run", format!("预演：将{label}")); }
            match mode {
                Mode::Background => {
                    if let Some(el) = element_at(ctx, *x as f64, *y as f64) {
                        let t = need_target(ctx)?;
                        ctx.platform.ax_press(t, el).map_err(|e| ExecError::new(e.0))?;
                        return ok("ax-press", format!("已在「{}」中点击「{}」", t.app_name, el.label));
                    }
                    let t = need_target(ctx)?;
                    let (sx, sy) = frame_to_screen_xy(ctx, *x as f64, *y as f64);
                    ctx.platform.click_at(sx, sy, *button, *count, InputMode::Background, Some(t)).map_err(|e| ExecError::new(e.0))?;
                    ok("pid-events", format!("已向「{}」发送点击", t.app_name))
                }
                Mode::Drive => {
                    let (sx, sy) = frame_to_screen_xy(ctx, *x as f64, *y as f64);
                    ctx.platform.drive(&DriveAction::Click { x: sx, y: sy, button: *button, count: *count }).map_err(|e| ExecError::new(e.0))?;
                    ok("hid-events", format!("已{label}"))
                }
                _ => ok("dry-run", String::new()),
            }
        }
        Command::Double { x, y } => {
            let c = Command::Click { x: *x, y: *y, button: MouseButton::Left, count: 2 };
            execute(&c, ctx).map(|mut o| { if o.detail.starts_with("预演") { o.detail = format!("预演：将双击 ({x}, {y})"); } o })
        }
        Command::Drag { x1, y1, x2, y2 } => {
            ensure_in_frame(ctx, *x1, *y1)?;
            ensure_in_frame(ctx, *x2, *y2)?;
            if dry { return ok("dry-run", format!("预演：将从 ({x1}, {y1}) 拖到 ({x2}, {y2})")); }
            match mode {
                Mode::Drive => {
                    let (sx1, sy1) = frame_to_screen_xy(ctx, *x1 as f64, *y1 as f64);
                    let (sx2, sy2) = frame_to_screen_xy(ctx, *x2 as f64, *y2 as f64);
                    ctx.platform.drive(&DriveAction::Drag { x1: sx1, y1: sy1, x2: sx2, y2: sy2 }).map_err(|e| ExecError::new(e.0))?;
                    ok("hid-events", "已完成拖动".into())
                }
                Mode::Background => Err(ExecError::new("后台模式不支持拖动（会移动指针），请改用点击/滚动，或在设置中允许后切到接管模式。")),
                _ => ok("dry-run", String::new()),
            }
        }
        Command::Scroll { x, y, dx, dy } => {
            ensure_in_frame(ctx, *x, *y)?;
            if dry { return ok("dry-run", format!("预演：将滚动（{dx}, {dy}）")); }
            match mode {
                Mode::Background => {
                    let t = need_target(ctx)?;
                    let (sx, sy) = frame_to_screen_xy(ctx, *x as f64, *y as f64);
                    ctx.platform.scroll_at(sx, sy, *dx, *dy, InputMode::Background, Some(t)).map_err(|e| ExecError::new(e.0))?;
                    ok("pid-events", "已滚动".into())
                }
                Mode::Drive => {
                    let (sx, sy) = frame_to_screen_xy(ctx, *x as f64, *y as f64);
                    ctx.platform.drive(&DriveAction::Scroll { x: sx, y: sy, dx: *dx, dy: *dy }).map_err(|e| ExecError::new(e.0))?;
                    ok("hid-events", "已滚动".into())
                }
                _ => ok("dry-run", String::new()),
            }
        }
        Command::Type { text } => {
            if dry { return ok("dry-run", format!("预演：将输入「{}」", trunc(text, 30))); }
            match mode {
                Mode::Background => {
                    let t = need_target(ctx)?;
                    ctx.platform.type_text(text, InputMode::Background, Some(t)).map_err(|e| ExecError::new(e.0))?;
                    ok("ax-insert", format!("已输入 {} 个字", text.chars().count()))
                }
                Mode::Drive => {
                    ctx.platform.type_text(text, InputMode::Drive, None).map_err(|e| ExecError::new(e.0))?;
                    ok("hid-events", format!("已输入 {} 个字", text.chars().count()))
                }
                _ => ok("dry-run", String::new()),
            }
        }
        Command::Press { keys } => {
            if dry { return ok("dry-run", format!("预演：将按键 {}", keys.join("+"))); }
            match mode {
                Mode::Background => {
                    let t = need_target(ctx)?;
                    ctx.platform.background_key(keys, t).map_err(|e| ExecError::new(e.0))?;
                    ok("pid-events", format!("已向「{}」发送按键 {}", t.app_name, keys.join("+")))
                }
                Mode::Drive => {
                    ctx.platform.key(keys, KeyPhase::Press).map_err(|e| ExecError::new(e.0))?;
                    ok("hid-events", format!("已按键 {}", keys.join("+")))
                }
                _ => ok("dry-run", String::new()),
            }
        }
        Command::HoldKey { key } => {
            if dry { return ok("dry-run", format!("预演：将按住 {key}")); }
            match mode {
                Mode::Drive => {
                    ctx.platform.key(std::slice::from_ref(key), KeyPhase::Down).map_err(|e| ExecError::new(e.0))?;
                    ctx.held_keys.lock().unwrap().push(key.clone());
                    ok("hid-events", format!("按住 {key}"))
                }
                _ => Err(ExecError::new("后台模式不支持按住按键，请改用 press 或切换到接管模式。")),
            }
        }
        Command::ReleaseKey { key } => {
            if dry { return ok("dry-run", format!("预演：将松开 {key}")); }
            match mode {
                Mode::Drive => {
                    ctx.platform.key(std::slice::from_ref(key), KeyPhase::Up).map_err(|e| ExecError::new(e.0))?;
                    ctx.held_keys.lock().unwrap().retain(|k| k != key);
                    ok("hid-events", format!("松开 {key}"))
                }
                _ => Err(ExecError::new("后台模式不支持按住按键，请改用 press 或切换到接管模式。")),
            }
        }
        Command::HoldMouse { button } => {
            if dry { return ok("dry-run", format!("预演：将按住鼠标{button:?}")); }
            match mode {
                Mode::Drive => {
                    ctx.platform.mouse_button(*button, true).map_err(|e| ExecError::new(e.0))?;
                    ctx.held_mouse.lock().unwrap().push(*button);
                    ok("hid-events", "按住鼠标".into())
                }
                _ => Err(ExecError::new("后台模式不支持按住鼠标，请切换到接管模式。")),
            }
        }
        Command::ReleaseMouse => {
            if dry { return ok("dry-run", "预演：将松开鼠标".into()); }
            match mode {
                Mode::Drive => {
                    ctx.platform.mouse_button(MouseButton::Left, false).map_err(|e| ExecError::new(e.0))?;
                    ctx.held_mouse.lock().unwrap().clear();
                    ok("hid-events", "松开鼠标".into())
                }
                _ => Err(ExecError::new("后台模式不支持鼠标按住/松开，请切换到接管模式。")),
            }
        }
        Command::Wait { ms } => ok("noop", format!("等待 {ms} 毫秒")),
        Command::Inspect { x, y, w, h } => {
            let Some(frame) = ctx.frame else { return Err(ExecError::new("当前没有屏幕画面，无法查看区域内容。")); };
            let lines = ctx.platform.ocr(frame).map_err(|e| ExecError::new(format!("识别画面文字失败：{}", e.0)))?;
            let (x0, y0, x1, y1) = (*x as f64, *y as f64, (*x + *w) as f64, (*y + *h) as f64);
            let picked: Vec<String> = lines.into_iter().filter(|l| {
                let cx = l.bbox[0] as f64 + l.bbox[2] as f64 / 2.0;
                let cy = l.bbox[1] as f64 + l.bbox[3] as f64 / 2.0;
                cx >= x0 && cx <= x1 && cy >= y0 && cy <= y1
            }).map(|l| l.text).take(16).collect();
            let detail = if picked.is_empty() { "该区域没有识别到文字。".to_string() } else { format!("区域文字：{}", trunc(&picked.join(" / "), 260)) };
            ok("ocr", detail)
        }
        Command::PressElement { n } => {
            let el = find_element(ctx, *n)?.clone();
            if el.secure { return Err(ExecError::denied("出于隐私保护，轻落不会操作密码或安全输入框。")); }
            if !el.enabled { return Err(ExecError::new(format!("元素 #{}「{}」当前不可用。", el.index, el.label))); }
            if dry { return ok("dry-run", format!("预演：将点击元素 #{}「{}」", el.index, el.label)); }
            match mode {
                Mode::Background => {
                    let t = need_target(ctx)?;
                    ctx.platform.ax_press(t, &el).map_err(|e| ExecError::new(e.0))?;
                    ok("ax-press", format!("已点击「{}」", el.label))
                }
                Mode::Drive => {
                    let (cx, cy) = element_center(&el).ok_or_else(|| ExecError::new("元素没有位置信息，无法点击。"))?;
                    let (sx, sy) = frame_to_screen_xy(ctx, cx, cy);
                    ctx.platform.drive(&DriveAction::Click { x: sx, y: sy, button: MouseButton::Left, count: 1 }).map_err(|e| ExecError::new(e.0))?;
                    ok("hid-events", format!("已点击「{}」", el.label))
                }
                _ => ok("dry-run", String::new()),
            }
        }
        Command::TypeElement { n, text } => {
            let el = find_element(ctx, *n)?.clone();
            if el.secure && !dry { return Err(ExecError::denied("出于隐私保护，轻落不会向密码框输入内容。")); }
            if !is_editable_role(&el.role) {
                return Err(ExecError::new(format!("元素 #{}「{}」是{}，不能输入文字；请用 press #{} 点击它，只有输入框/文本域才能用 type #{}。", el.index, el.label, el.role, el.index, el.index)));
            }
            if dry { return ok("dry-run", format!("预演：将在 #{}「{}」输入「{}」", el.index, el.label, trunc(text, 24))); }
            match mode {
                Mode::Background => {
                    let t = need_target(ctx)?;
                    ctx.platform.ax_set_text(t, &el, text).map_err(|e| ExecError::new(e.0))?;
                    ok("ax-insert", format!("已在「{}」输入 {} 个字", el.label, text.chars().count()))
                }
                Mode::Drive => {
                    let (cx, cy) = element_center(&el).ok_or_else(|| ExecError::new("元素没有位置信息，无法点击。"))?;
                    let (sx, sy) = frame_to_screen_xy(ctx, cx, cy);
                    ctx.platform.drive(&DriveAction::Click { x: sx, y: sy, button: MouseButton::Left, count: 1 }).map_err(|e| ExecError::new(e.0))?;
                    ctx.platform.type_text(text, InputMode::Drive, None).map_err(|e| ExecError::new(e.0))?;
                    ok("hid-events", format!("已在「{}」输入 {} 个字", el.label, text.chars().count()))
                }
                _ => ok("dry-run", String::new()),
            }
        }
        Command::FocusElement { n } => {
            let el = find_element(ctx, *n)?.clone();
            if el.secure && !dry { return Err(ExecError::denied("出于隐私保护，轻落不会聚焦密码框。")); }
            if dry { return ok("dry-run", format!("预演：将聚焦 #{}「{}」", el.index, el.label)); }
            match mode {
                Mode::Background => {
                    let t = need_target(ctx)?;
                    ctx.platform.ax_focus(t, &el).map_err(|e| ExecError::new(e.0))?;
                    ok("ax-focus", format!("已聚焦「{}」", el.label))
                }
                Mode::Drive => {
                    let (cx, cy) = element_center(&el).ok_or_else(|| ExecError::new("元素没有位置信息，无法点击。"))?;
                    let (sx, sy) = frame_to_screen_xy(ctx, cx, cy);
                    ctx.platform.drive(&DriveAction::Click { x: sx, y: sy, button: MouseButton::Left, count: 1 }).map_err(|e| ExecError::new(e.0))?;
                    ok("hid-events", format!("已聚焦「{}」", el.label))
                }
                _ => ok("dry-run", String::new()),
            }
        }
        Command::Open { target } => {
            if target.starts_with("routine:") { return Err(ExecError::new("例程应由编排层执行")); }
            if dry { return ok("dry-run", format!("预演：将打开「{target}」")); }
            // 打开应用或网址时让窗口显示到前台：用户能看到它，下一轮也能以它为新目标。
            let opened = ctx.platform.open_target(target, false).map_err(|e| ExecError::new(e.0))?;
            ok(if mode == Mode::Background { "pid-events" } else { "hid-events" }, opened.detail)
        }
        Command::Point { x, y, label } => {
            emit(ctx, CoreEvent::Draw { task_id: Some(ctx.task_id.to_string()), op: DrawOp::Point { x: *x as f64, y: *y as f64, label: label.clone(), describe: None } });
            ok("overlay", format!("指向 ({x}, {y})"))
        }
        Command::PointDescribe { .. } => Err(ExecError::new("point \"描述\" 应由编排层先定位")),
        Command::Draw(op) => {
            let resolved = resolve_draw(op, ctx.elements)?;
            if matches!(resolved, DrawOp::Clear) {
                emit(ctx, CoreEvent::Draw { task_id: Some(ctx.task_id.to_string()), op: DrawOp::Clear });
                emit(ctx, CoreEvent::DrawCleared);
            } else {
                emit(ctx, CoreEvent::Draw { task_id: Some(ctx.task_id.to_string()), op: resolved });
            }
            ok("overlay", "已在屏幕上标注".into())
        }
        Command::Say { text } => Ok(ExecOutcome { observed_via: "noop".into(), detail: "已回答".into(), answer: Some(text.clone()) }),
        Command::Done { summary } => ok("noop", summary.clone()),
        Command::Note { .. } | Command::TaskAdd { .. } | Command::TaskActivate { .. } | Command::TaskDone { .. } => ok("noop", String::new()),
        Command::Unknown { line } => Err(ExecError::new(format!("无法识别的命令：{}", trunc(line, 40)))),
    }
}

/// Release any keys or mouse buttons still held by the agent (called when a task ends or is cancelled).
pub fn release_held(platform: &dyn Platform, held_keys: &Mutex<Vec<String>>, held_mouse: &Mutex<Vec<MouseButton>>) {
    let keys: Vec<String> = std::mem::take(&mut *held_keys.lock().unwrap());
    for k in keys { let _ = platform.key(&[k], KeyPhase::Up); }
    let buttons: Vec<MouseButton> = std::mem::take(&mut *held_mouse.lock().unwrap());
    for b in buttons { let _ = platform.mouse_button(b, false); }
}

fn is_editable_role(role: &str) -> bool {
    matches!(role, "输入框" | "文本域" | "搜索框" | "组合框" | "AXTextField" | "AXTextArea" | "AXSearchField" | "AXComboBox")
}

fn trunc(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max).collect::<String>()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::*;
    use qingluo_platform::MockPlatform;
    use std::sync::Arc;

    fn setup(mode: Mode) -> (Arc<MockPlatform>, broadcast::Sender<CoreEvent>, Vec<AxElement>, Frame, AppTarget, Mutex<Vec<String>>, Mutex<Vec<MouseButton>>) {
        let m = Arc::new(MockPlatform::demo());
        let (tx, _rx) = broadcast::channel(64);
        let target = AppTarget { app_name: "微信".into(), pid: 4321, start_time: 1, title: "微信".into(), window_id: Some(1), exe: Some("WeChat".into()) };
        let els = vec![
            AxElement { index: 0, role: "输入框".into(), label: "输入框".into(), value: None, frame: Some([100.0, 100.0, 200.0, 40.0]), secure: false, enabled: true, fingerprint: "a".into() },
            AxElement { index: 1, role: "按钮".into(), label: "发送(S)".into(), value: None, frame: Some([400.0, 100.0, 60.0, 40.0]), secure: false, enabled: true, fingerprint: "b".into() },
            AxElement { index: 2, role: "输入框".into(), label: "密码".into(), value: Some("x".into()), frame: Some([100.0, 300.0, 200.0, 40.0]), secure: true, enabled: true, fingerprint: "c".into() },
        ];
        let frame = Frame { jpeg: vec![1], width: 1280, height: 720, captured_at_ms: 0, display_origin: [0, 0], display_size: [2560, 1440], scale_factor: 2.0, target: None, mime: "image/jpeg".into() };
        (m, tx, els, frame, target, Mutex::new(vec![]), Mutex::new(vec![]))
    }

    macro_rules! ctx {
        ($m:expr, $tx:expr, $els:expr, $frame:expr, $target:expr, $hk:expr, $hm:expr, $mode:expr) => {
            ExecCtx { mode: $mode, platform: $m.as_ref(), task_id: "t1", target: Some(&$target), frame: Some(&$frame), elements: &$els, events: &$tx, held_keys: &$hk, held_mouse: &$hm }
        };
    }

    #[test]
    fn dry_run_never_posts_input_and_maps_coordinates_only_for_display() {
        let (m, tx, els, frame, target, hk, hm) = setup(Mode::DryRun);
        let c = ctx!(m, tx, els, frame, target, hk, hm, Mode::DryRun);
        let o = execute(&Command::Click { x: 120, y: 120, button: MouseButton::Left, count: 1 }, &c).unwrap();
        assert_eq!(o.observed_via, "dry-run");
        let o2 = execute(&Command::Type { text: "你好".into() }, &c).unwrap();
        assert!(o2.detail.contains("预演"));
        let o3 = execute(&Command::Open { target: "微信".into() }, &c).unwrap();
        assert!(o3.detail.contains("将打开"));
        assert!(m.calls().is_empty(), "dry run must not touch platform: {:?}", m.calls());
    }

    #[test]
    fn type_element_on_button_is_rejected_with_press_hint() {
        let (m, tx, els, frame, target, hk, hm) = setup(Mode::Background);
        let c = ctx!(m, tx, els, frame, target, hk, hm, Mode::Background);
        let e = execute(&Command::TypeElement { n: 1, text: "1".into() }, &c).unwrap_err();
        assert!(e.message.contains("按钮") && e.message.contains("press #1"), "{}", e.message);
        assert!(m.calls().is_empty(), "typing into a button must not touch the platform: {:?}", m.calls());
        let ok = execute(&Command::TypeElement { n: 0, text: "你好".into() }, &c).unwrap();
        assert!(ok.detail.contains("输入"), "{}", ok.detail);
    }

    #[test]
    fn out_of_frame_pointer_command_is_rejected_with_frame_hint() {
        let (m, tx, els, frame, target, hk, hm) = setup(Mode::Background);
        let c = ctx!(m, tx, els, frame, target, hk, hm, Mode::Background);
        let e = execute(&Command::Click { x: 345, y: 867, button: MouseButton::Left, count: 1 }, &c).unwrap_err();
        assert!(e.message.contains("超出画面") && e.message.contains("1280x720"), "{}", e.message);
        let e2 = execute(&Command::Scroll { x: 345, y: 867, dx: 0, dy: 300 }, &c).unwrap_err();
        assert!(e2.message.contains("超出画面"), "{}", e2.message);
        assert!(m.calls().is_empty(), "out-of-frame actions must not touch the platform: {:?}", m.calls());
    }

    #[test]
    fn background_prefers_ax_element_and_maps_frame_pixels_to_screen() {
        let (m, tx, els, frame, target, hk, hm) = setup(Mode::Background);
        let c = ctx!(m, tx, els, frame, target, hk, hm, Mode::Background);
        execute(&Command::PressElement { n: 1 }, &c).unwrap();
        assert!(m.calls().iter().any(|s| s == "ax_press:微信:#1:发送(S)"));
        execute(&Command::Click { x: 10, y: 20, button: MouseButton::Left, count: 1 }, &c).unwrap();
        // 10,20 frame px at 2x scale -> 20,40 screen physical px; not on any element.
        assert!(m.calls().iter().any(|s| s.contains("click:Background:20,40:Leftx1:微信")), "{:?}", m.calls());
        execute(&Command::Type { text: "你好，世界".into() }, &c).unwrap();
        assert!(m.calls().iter().any(|s| s == "type:Background:微信:你好，世界"));
        execute(&Command::Scroll { x: 100, y: 100, dx: 0, dy: 576 }, &c).unwrap();
        assert!(m.calls().iter().any(|s| s.contains("scroll:Background:200,200:0,576:微信")));
    }

    #[test]
    fn guide_refuses_acting_and_allows_drawing() {
        let (m, tx, els, frame, target, hk, hm) = setup(Mode::Guide);
        let c = ctx!(m, tx, els, frame, target, hk, hm, Mode::Guide);
        let e = execute(&Command::Click { x: 120, y: 120, button: MouseButton::Left, count: 1 }, &c).unwrap_err();
        assert!(e.denied);
        assert!(m.calls().is_empty());
        let mut rx = tx.subscribe();
        execute(&Command::Draw(DrawOp::Box { x: 0.0, y: 0.0, w: 0.0, h: 0.0, label: Some("这里".into()), element: Some(1) }), &c).unwrap();
        match rx.try_recv().unwrap() {
            CoreEvent::Draw { op: DrawOp::Box { x, y, w, h, label, element }, .. } => {
                assert_eq!((x, y, w, h), (400.0, 100.0, 60.0, 40.0));
                assert_eq!(label.as_deref(), Some("这里"));
                assert!(element.is_none());
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn secure_elements_are_never_acted_on_or_drawn_over() {
        let (m, tx, els, frame, target, hk, hm) = setup(Mode::Background);
        let c = ctx!(m, tx, els, frame, target, hk, hm, Mode::Background);
        assert!(execute(&Command::PressElement { n: 2 }, &c).unwrap_err().denied);
        assert!(execute(&Command::Draw(DrawOp::Box { x: 0.0, y: 0.0, w: 0.0, h: 0.0, label: None, element: Some(2) }), &c).unwrap_err().message.contains("隐私"));
        assert!(m.calls().is_empty());
    }

    #[test]
    fn missing_element_and_background_drag_give_actionable_chinese_errors() {
        let (m, tx, els, frame, target, hk, hm) = setup(Mode::Background);
        let c = ctx!(m, tx, els, frame, target, hk, hm, Mode::Background);
        assert!(execute(&Command::PressElement { n: 9 }, &c).unwrap_err().message.contains("元素 #9 不存在"));
        assert!(execute(&Command::Drag { x1: 1, y1: 1, x2: 2, y2: 2 }, &c).unwrap_err().message.contains("接管模式"));
        // Background without a target app.
        let c2 = ExecCtx { target: None, ..c };
        assert!(execute(&Command::Press { keys: vec!["enter".into()] }, &c2).unwrap_err().message.contains("目标应用"));
    }

    #[test]
    fn drive_holds_track_buttons_and_keys_for_release() {
        let (m, tx, els, frame, target, hk, hm) = setup(Mode::Drive);
        let c = ctx!(m, tx, els, frame, target, hk, hm, Mode::Drive);
        execute(&Command::HoldKey { key: "shift".into() }, &c).unwrap();
        execute(&Command::HoldMouse { button: MouseButton::Left }, &c).unwrap();
        execute(&Command::Click { x: 10, y: 10, button: MouseButton::Left, count: 1 }, &c).unwrap();
        assert!(m.calls().iter().any(|s| s == "drive:click:20,20:Left:1"));
        assert_eq!(hk.lock().unwrap().len(), 1);
        assert_eq!(hm.lock().unwrap().len(), 1);
        release_held(m.as_ref(), &hk, &hm);
        assert!(hk.lock().unwrap().is_empty());
        assert!(hm.lock().unwrap().is_empty());
        assert!(m.calls().iter().any(|s| s == "key:Up:shift"));
        assert!(m.calls().iter().any(|s| s == "mouse_button:Left:up"));
    }

    #[test]
    fn inspect_uses_ocr_lines_in_rect() {
        let (m, tx, els, frame, target, hk, hm) = setup(Mode::DryRun);
        m.set_ocr(vec![
            OcrLine { text: "发送(S)".into(), confidence: 0.9, bbox: [900, 780, 80, 40] },
            OcrLine { text: "你好".into(), confidence: 0.9, bbox: [10, 10, 40, 20] },
        ]);
        let c = ctx!(m, tx, els, frame, target, hk, hm, Mode::DryRun);
        let o = execute(&Command::Inspect { x: 800, y: 700, w: 300, h: 200 }, &c).unwrap();
        assert!(o.detail.contains("发送(S)"));
        assert!(!o.detail.contains("你好"));
    }
}
