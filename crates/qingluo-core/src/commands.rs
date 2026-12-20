use crate::types::{DrawOp, MouseButton};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    Move { x: i32, y: i32 },
    Click { x: i32, y: i32, button: MouseButton, count: u8 },
    Double { x: i32, y: i32 },
    Drag { x1: i32, y1: i32, x2: i32, y2: i32 },
    Scroll { x: i32, y: i32, dx: i32, dy: i32 },
    Type { text: String },
    Press { keys: Vec<String> },
    HoldKey { key: String },
    ReleaseKey { key: String },
    Wait { ms: u64 },
    HoldMouse { button: MouseButton },
    ReleaseMouse,
    Inspect { x: i32, y: i32, w: i32, h: i32 },
    Say { text: String },
    Done { summary: String },
    TaskAdd { text: String },
    TaskActivate { id: String },
    TaskDone { id: String },
    Note { text: String },
    Point { x: i32, y: i32, label: Option<String> },
    PointDescribe { text: String },
    PressElement { n: u32 },
    TypeElement { n: u32, text: String },
    FocusElement { n: u32 },
    Open { target: String },
    Draw(DrawOp),
    Unknown { line: String },
}

impl Command {
    /// Whether carrying out this command changes the outside world (posts input or opens things).
    pub fn is_acting(&self) -> bool {
        matches!(
            self,
            Command::Move { .. }
                | Command::Click { .. }
                | Command::Double { .. }
                | Command::Drag { .. }
                | Command::Scroll { .. }
                | Command::Type { .. }
                | Command::Press { .. }
                | Command::HoldKey { .. }
                | Command::ReleaseKey { .. }
                | Command::HoldMouse { .. }
                | Command::ReleaseMouse
                | Command::PressElement { .. }
                | Command::TypeElement { .. }
                | Command::FocusElement { .. }
                | Command::Open { .. }
        )
    }

    pub fn is_draw(&self) -> bool { matches!(self, Command::Draw(_) | Command::Point { .. } | Command::PointDescribe { .. }) }

    /// Short Chinese label used in the step timeline.
    pub fn label(&self) -> String {
        match self {
            Command::Move { x, y } => format!("移动鼠标到 ({x}, {y})"),
            Command::Click { x, y, button, count } => {
                let b = match button { MouseButton::Left => "左键", MouseButton::Right => "右键", MouseButton::Middle => "中键" };
                if *count > 1 { format!("{b}点击 {count} 次 ({x}, {y})") } else { format!("点击{b} ({x}, {y})") }
            }
            Command::Double { x, y } => format!("双击 ({x}, {y})"),
            Command::Drag { x1, y1, x2, y2 } => format!("拖动 ({x1}, {y1}) → ({x2}, {y2})"),
            Command::Scroll { dx, dy, .. } => format!("滚动（{dx}, {dy}）"),
            Command::Type { text } => format!("输入「{}」", ellipsis(text, 24)),
            Command::Press { keys } => format!("按键 {}", keys.join("+")),
            Command::HoldKey { key } => format!("按住 {key}"),
            Command::ReleaseKey { key } => format!("松开 {key}"),
            Command::Wait { ms } => format!("等待 {ms} 毫秒"),
            Command::HoldMouse { button } => format!("按住鼠标{button:?}"),
            Command::ReleaseMouse => "松开鼠标".into(),
            Command::Inspect { .. } => "查看区域内容".into(),
            Command::Say { text } => format!("回答：{}", ellipsis(text, 30)),
            Command::Done { summary } => format!("完成：{}", ellipsis(summary, 36)),
            Command::TaskAdd { text } => format!("添加任务：{}", ellipsis(text, 24)),
            Command::TaskActivate { id } => format!("切换到任务 {id}"),
            Command::TaskDone { id } => format!("标记任务 {id} 完成"),
            Command::Note { text } => format!("记住：{}", ellipsis(text, 24)),
            Command::Point { label, .. } => format!("指向{}", label.clone().map(|l| format!("「{l}」")).unwrap_or_default()),
            Command::PointDescribe { text } => format!("指向「{}」", ellipsis(text, 24)),
            Command::PressElement { n } => format!("点击元素 #{n}"),
            Command::TypeElement { n, text } => format!("在元素 #{n} 输入「{}」", ellipsis(text, 20)),
            Command::FocusElement { n } => format!("聚焦元素 #{n}"),
            Command::Open { target } => format!("打开「{}」", ellipsis(target, 30)),
            Command::Draw(op) => match op {
                DrawOp::Box { label, .. } => format!("画框{}", label.clone().map(|l| format!("「{l}」")).unwrap_or_default()),
                DrawOp::Circle { .. } => "画圈".into(),
                DrawOp::Ellipse { .. } => "画椭圆".into(),
                DrawOp::Line { .. } => "画线".into(),
                DrawOp::Arrow { label, .. } => format!("画箭头{}", label.clone().map(|l| format!("「{l}」")).unwrap_or_default()),
                DrawOp::Stroke { .. } => "手写标记".into(),
                DrawOp::Step { k, .. } => format!("标注第 {k} 步"),
                DrawOp::Label { text, .. } => format!("标注「{}」", ellipsis(text, 20)),
                DrawOp::Card { .. } => "显示答案卡".into(),
                DrawOp::Point { .. } => "指向位置".into(),
                DrawOp::Clear => "清除标记".into(),
            },
            Command::Unknown { line } => format!("未识别的指令：{}", ellipsis(line, 30)),
        }
    }
}

fn ellipsis(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max { s.to_string() } else { format!("{}…", s.chars().take(max).collect::<String>()) }
}

const KEYWORDS: &[&str] = &[
    "move", "click", "double", "drag", "scroll", "type", "press", "hold", "release", "wait", "inspect",
    "say", "done", "task", "note", "point", "focus", "open", "box", "highlight", "circle", "ellipse",
    "line", "arrow", "stroke", "step", "label", "card", "clear",
];

fn first_word(line: &str) -> Option<String> {
    line.split_whitespace().next().map(|w| w.to_ascii_lowercase())
}

/// True when a cleaned line starts with a known command keyword.
pub fn is_command_line(line: &str) -> bool {
    first_word(line).map(|w| KEYWORDS.contains(&w.as_str())).unwrap_or(false)
}

/// Strip markdown fences, list markers and numbering that models sometimes emit.
pub fn clean_line(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    if s.starts_with("```") { return String::new(); }
    loop {
        let before = s.clone();
        for p in ["- ", "* ", "• ", "> "] {
            if let Some(r) = s.strip_prefix(p) { s = r.trim_start().to_string(); }
        }
        // "1. " / "1) " numbering
        let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            let rest = &s[digits.len()..];
            if let Some(r) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")).or_else(|| rest.strip_prefix("、")) {
                s = r.trim_start().to_string();
            }
        }
        if s == before { break; }
    }
    s
}

/// Extract candidate command lines from a model reply chunk.
pub fn parse_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(clean_line)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("//"))
        .filter(|l| first_word(l).map(|w| KEYWORDS.contains(&w.as_str())).unwrap_or(false))
        .collect()
}

fn parse_quoted(s: &str) -> Option<(String, usize)> {
    let s = s.trim_start();
    let mut chars = s.char_indices();
    let (_, first) = chars.next()?;
    if first != '"' && first != '“' { return None; }
    let closing = if first == '“' { '”' } else { '"' };
    let mut out = String::new();
    let mut i = 1usize;
    let bytes = s.as_bytes();
    while i < s.len() {
        let c = s[i..].chars().next()?;
        if c == '\\' {
            let next = s[i + 1..].chars().next()?;
            match next {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                other => { out.push('\\'); out.push(other); }
            }
            i += 1 + next.len_utf8();
            continue;
        }
        if c == closing {
            return Some((out, i + c.len_utf8()));
        }
        out.push(c);
        i += c.len_utf8();
    }
    let _ = (bytes, i);
    None
}

/// Parse a quoted tail or take the remaining text verbatim.
fn parse_text_rest(s: &str) -> String {
    let t = s.trim();
    if t.starts_with('"') || t.starts_with('“') {
        if let Some((text, used)) = parse_quoted(t) {
            let trailing = t[used..].trim();
            if trailing.is_empty() { return text; }
        }
    }
    t.to_string()
}

fn parse_opt_label(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() { None } else { Some(parse_text_rest(t)) }
}

fn int(s: &str) -> Option<i32> { s.trim().trim_matches(|c| c == ',' || c == '，').parse::<f64>().ok().map(|v| v.round() as i32) }
fn float(s: &str) -> Option<f64> { s.trim().trim_matches(|c| c == ',' || c == '，').parse::<f64>().ok() }

fn parse_hash(s: &str) -> Option<u32> {
    s.trim().strip_prefix('#').and_then(|n| n.trim().parse::<u32>().ok())
}

fn button(s: &str) -> Option<MouseButton> {
    match s.to_ascii_lowercase().as_str() {
        "left" | "左键" | "左" => Some(MouseButton::Left),
        "right" | "右键" | "右" => Some(MouseButton::Right),
        "middle" | "中键" | "中" => Some(MouseButton::Middle),
        _ => None,
    }
}

fn normalize_key(k: &str) -> String {
    let k = k.trim().to_ascii_lowercase();
    match k.as_str() {
        "control" | "ctl" => "ctrl".into(),
        "command" | "⌘" | "super" | "win" | "windows" => "cmd".into(),
        "option" | "⌥" => "alt".into(),
        "return" | "↵" => "enter".into(),
        "escape" => "esc".into(),
        "del" => "delete".into(),
        "arrowleft" | "leftarrow" | "arrow_left" | "left_arrow" => "left".into(),
        "arrowright" | "rightarrow" | "arrow_right" | "right_arrow" => "right".into(),
        "arrowup" | "uparrow" | "arrow_up" | "up_arrow" => "up".into(),
        "arrowdown" | "downarrow" | "arrow_down" | "down_arrow" => "down".into(),
        "pgup" | "page_up" => "pageup".into(),
        "pgdn" | "pagedown" | "page_down" => "pagedown".into(),
        "spacebar" => "space".into(),
        other => other.to_string(),
    }
}

/// Accept the coordinate styles models commonly emit: `click 203,190`, `click (203, 190)`,
/// `drag (1, 2) (3, 4)` and full-width commas. Only the numeric prefix before any quoted text is
/// normalized, so quoted labels/text punctuation is left untouched.
fn normalize_coord_list(rest: &str) -> String {
    let quote = rest.find(|c| c == '"' || c == '“').unwrap_or(rest.len());
    let (head, tail) = rest.split_at(quote);
    if head.is_empty() { return rest.to_string(); }
    let cleaned: String = head.chars().map(|c| match c {
        ',' | '，' | '(' | ')' | '（' | '）' | '[' | ']' | '【' | '】' => ' ',
        _ => c,
    }).collect();
    let mut out = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if !tail.is_empty() {
        if !out.is_empty() { out.push(' '); }
        out.push_str(tail);
    }
    out
}

pub fn parse_command(raw: &str) -> Option<Command> {
    let line = clean_line(raw);
    if line.is_empty() { return None; }
    let mut it = line.splitn(2, char::is_whitespace);
    let verb = it.next()?.to_ascii_lowercase();
    let rest = it.next().unwrap_or("").trim();
    let rest_coords = normalize_coord_list(rest);
    let rc = rest_coords.trim();

    let cmd = match verb.as_str() {
        "move" => {
            let p: Vec<&str> = rc.split_whitespace().collect();
            if p.len() < 2 { return None; }
            Command::Move { x: int(p[0])?, y: int(p[1])? }
        }
        "click" => {
            let p: Vec<&str> = rc.split_whitespace().collect();
            if p.len() < 2 { return None; }
            let x = int(p[0])?; let y = int(p[1])?;
            let mut b = MouseButton::Left; let mut count = 1u8;
            for tok in &p[2..] {
                if let Some(bt) = button(tok) { b = bt; }
                else if let Some(n) = tok.strip_prefix('x').or_else(|| tok.strip_prefix('X')).or_else(|| tok.strip_prefix('×')) {
                    count = n.parse::<u8>().ok().filter(|n| (1..=5).contains(n)).unwrap_or(1);
                } else if let Ok(n) = tok.parse::<u8>() { count = n.clamp(1, 5); }
            }
            Command::Click { x, y, button: b, count }
        }
        "double" => {
            let p: Vec<&str> = rc.split_whitespace().collect();
            if p.len() < 2 { return None; }
            Command::Double { x: int(p[0])?, y: int(p[1])? }
        }
        "drag" => {
            let p: Vec<&str> = rc.split_whitespace().collect();
            if p.len() < 4 { return None; }
            Command::Drag { x1: int(p[0])?, y1: int(p[1])?, x2: int(p[2])?, y2: int(p[3])? }
        }
        "scroll" => {
            let p: Vec<&str> = rc.split_whitespace().collect();
            if p.len() < 2 { return None; }
            if p.len() >= 4 {
                Command::Scroll { x: int(p[0])?, y: int(p[1])?, dx: int(p[2])?, dy: int(p[3])? }
            } else {
                Command::Scroll { x: 0, y: 0, dx: 0, dy: int(p[0])? }
            }
        }
        "type" => {
            let r = rest.trim();
            if let Some(h) = r.split_whitespace().next().filter(|w| w.starts_with('#')) {
                let n = parse_hash(h)?;
                let after = r[h.len()..].trim();
                Command::TypeElement { n, text: parse_text_rest(after) }
            } else {
                if r.is_empty() { return None; }
                Command::Type { text: parse_text_rest(r) }
            }
        }
        "press" => {
            let r = rest.trim();
            if let Some(n) = parse_hash(r) { Command::PressElement { n } } else if r.is_empty() { return None; }
            else {
                let keys: Vec<String> = r.split('+').map(normalize_key).filter(|k| !k.is_empty()).collect();
                if keys.is_empty() { return None; }
                Command::Press { keys }
            }
        }
        "hold" => {
            if rest.is_empty() { return None; }
            if let Some(b) = rest.strip_prefix("mouse") {
                Command::HoldMouse { button: b.split_whitespace().next().and_then(button).unwrap_or(MouseButton::Left) }
            } else {
                Command::HoldKey { key: normalize_key(rest.split_whitespace().next()?) }
            }
        }
        "release" => {
            if rest.is_empty() { return None; }
            if rest.starts_with("mouse") { Command::ReleaseMouse }
            else { Command::ReleaseKey { key: normalize_key(rest.split_whitespace().next()?) } }
        }
        "wait" => {
            let v: f64 = rest.split_whitespace().next()?.parse().ok()?;
            Command::Wait { ms: (v.max(0.0) as u64).min(60_000) }
        }
        "inspect" => {
            let p: Vec<&str> = rc.split_whitespace().collect();
            if p.len() < 4 { return None; }
            Command::Inspect { x: int(p[0])?, y: int(p[1])?, w: int(p[2])?.max(1), h: int(p[3])?.max(1) }
        }
        "say" => { if rest.is_empty() { return None; } Command::Say { text: parse_text_rest(rest) } }
        "done" => Command::Done { summary: if rest.is_empty() { "已完成".into() } else { parse_text_rest(rest) } },
        "task" => {
            let mut w = rest.splitn(2, char::is_whitespace);
            let sub = w.next()?.to_ascii_lowercase();
            let tail = w.next().unwrap_or("").trim();
            match sub.as_str() {
                "add" => Command::TaskAdd { text: parse_text_rest(tail) },
                "activate" => Command::TaskActivate { id: tail.split_whitespace().next().unwrap_or("").to_string() },
                "done" => Command::TaskDone { id: tail.split_whitespace().next().unwrap_or("").to_string() },
                _ => return None,
            }
        }
        "note" => Command::Note { text: parse_text_rest(rest) },
        "focus" => Command::FocusElement { n: parse_hash(rest)? },
        "open" => { if rest.is_empty() { return None; } Command::Open { target: parse_text_rest(rest) } }
        "point" => {
            let r = rest.trim();
            if r.starts_with('"') || r.starts_with('“') {
                Command::PointDescribe { text: parse_text_rest(r) }
            } else {
                let p: Vec<&str> = rc.splitn(3, char::is_whitespace).collect();
                if p.len() < 2 { return None; }
                let x = int(p[0])?; let y = int(p[1])?;
                Command::Point { x, y, label: p.get(2).and_then(|s| parse_opt_label(s)) }
            }
        }
        "clear" => Command::Draw(DrawOp::Clear),
        "box" | "highlight" => {
            let r = rc;
            if let Some(h) = r.split_whitespace().next().filter(|w| w.starts_with('#')) {
                let el = parse_hash(h)?;
                let after = r[h.len()..].trim();
                Command::Draw(DrawOp::Box { x: 0.0, y: 0.0, w: 0.0, h: 0.0, label: parse_opt_label(after), element: Some(el) })
            } else {
                let p: Vec<&str> = r.splitn(5, char::is_whitespace).collect();
                if p.len() < 4 { return None; }
                let (x, y, w, h) = (float(p[0])?, float(p[1])?, float(p[2])?, float(p[3])?);
                Command::Draw(DrawOp::Box { x, y, w, h, label: p.get(4).and_then(|s| parse_opt_label(s)), element: None })
            }
        }
        "circle" => {
            let r = rc;
            if let Some(h) = r.split_whitespace().next().filter(|w| w.starts_with('#')) {
                let el = parse_hash(h)?;
                let after = r[h.len()..].trim();
                Command::Draw(DrawOp::Circle { x: 0.0, y: 0.0, r: 0.0, label: parse_opt_label(after), element: Some(el) })
            } else {
                let p: Vec<&str> = r.splitn(4, char::is_whitespace).collect();
                if p.len() < 3 { return None; }
                Command::Draw(DrawOp::Circle { x: float(p[0])?, y: float(p[1])?, r: float(p[2])?.max(4.0), label: p.get(3).and_then(|s| parse_opt_label(s)), element: None })
            }
        }
        "ellipse" => {
            let r = rc;
            if let Some(h) = r.split_whitespace().next().filter(|w| w.starts_with('#')) {
                let el = parse_hash(h)?;
                let after = r[h.len()..].trim();
                Command::Draw(DrawOp::Ellipse { x: 0.0, y: 0.0, w: 0.0, h: 0.0, label: parse_opt_label(after), element: Some(el) })
            } else {
                let p: Vec<&str> = r.splitn(5, char::is_whitespace).collect();
                if p.len() < 4 { return None; }
                Command::Draw(DrawOp::Ellipse { x: float(p[0])?, y: float(p[1])?, w: float(p[2])?, h: float(p[3])?, label: p.get(4).and_then(|s| parse_opt_label(s)), element: None })
            }
        }
        "line" | "arrow" => {
            let r = rc;
            if verb == "arrow" {
                if let Some(h) = r.split_whitespace().next().filter(|w| w.starts_with('#')) {
                    let el = parse_hash(h)?;
                    let after = r[h.len()..].trim();
                    return Some(Command::Draw(DrawOp::Arrow { x1: 0.0, y1: 0.0, x2: 0.0, y2: 0.0, label: parse_opt_label(after), element: Some(el) }));
                }
            }
            let p: Vec<&str> = r.splitn(5, char::is_whitespace).collect();
            if p.len() < 4 { return None; }
            let (x1, y1, x2, y2) = (float(p[0])?, float(p[1])?, float(p[2])?, float(p[3])?);
            if verb == "line" { Command::Draw(DrawOp::Line { x1, y1, x2, y2 }) }
            else { Command::Draw(DrawOp::Arrow { x1, y1, x2, y2, label: p.get(4).and_then(|s| parse_opt_label(s)), element: None }) }
        }
        "stroke" => {
            let nums: Vec<f64> = rc.split_whitespace().filter_map(|t| t.parse::<f64>().ok()).collect();
            if nums.len() < 4 || nums.len() % 2 != 0 { return None; }
            let points: Vec<[f64; 2]> = nums.chunks(2).take(48).map(|c| [c[0], c[1]]).collect();
            Command::Draw(DrawOp::Stroke { points })
        }
        "step" => {
            let r = rc;
            let mut w = r.splitn(2, char::is_whitespace);
            let k: u32 = w.next()?.parse().ok()?;
            if !(1..=99).contains(&k) { return None; }
            let tail = w.next().unwrap_or("").trim();
            if let Some(h) = tail.split_whitespace().next().filter(|s| s.starts_with('#')) {
                let el = parse_hash(h)?;
                let after = tail[h.len()..].trim();
                Command::Draw(DrawOp::Step { k, x: 0.0, y: 0.0, label: parse_opt_label(after), element: Some(el) })
            } else {
                let p: Vec<&str> = tail.splitn(3, char::is_whitespace).collect();
                if p.len() < 2 { return None; }
                Command::Draw(DrawOp::Step { k, x: float(p[0])?, y: float(p[1])?, label: p.get(2).and_then(|s| parse_opt_label(s)), element: None })
            }
        }
        "label" | "card" => {
            let r = rest.trim();
            if let Some(h) = r.split_whitespace().next().filter(|s| s.starts_with('#')) {
                let el = parse_hash(h)?;
                let text = parse_text_rest(r[h.len()..].trim());
                if text.is_empty() { return None; }
                if verb == "label" {
                    Command::Draw(DrawOp::Label { x: 0.0, y: 0.0, text, element: Some(el) })
                } else {
                    Command::Draw(DrawOp::Card { x: 0.0, y: 0.0, text, element: Some(el) })
                }
            } else {
                let mut w = r.splitn(3, char::is_whitespace);
                let x = float(w.next()?)?;
                let y = float(w.next()?)?;
                let text = parse_text_rest(w.next().unwrap_or(""));
                if text.is_empty() { return None; }
                if verb == "label" {
                    Command::Draw(DrawOp::Label { x, y, text, element: None })
                } else {
                    Command::Draw(DrawOp::Card { x, y, text, element: None })
                }
            }
        }
        _ => return None,
    };
    Some(cmd)
}

/// Translate 0-1000 normalized model coordinates into screenshot pixel coordinates.
pub fn command_to_pixels(cmd: Command, w: u32, h: u32) -> Command {
    let w = w.max(1) as f64;
    let h = h.max(1) as f64;
    let x = |v: i32| ((v as f64 / 1000.0 * w).round() as i32).clamp(0, (w as i32 - 1).max(0));
    let y = |v: i32| ((v as f64 / 1000.0 * h).round() as i32).clamp(0, (h as i32 - 1).max(0));
    let sx = |v: i32| ((v as f64 / 1000.0 * w).round() as i32).max(1);
    let sy = |v: i32| ((v as f64 / 1000.0 * h).round() as i32).max(1);
    match cmd {
        Command::Move { x: cx, y: cy } => Command::Move { x: x(cx), y: y(cy) },
        Command::Click { x: cx, y: cy, button, count } => Command::Click { x: x(cx), y: y(cy), button, count },
        Command::Double { x: cx, y: cy } => Command::Double { x: x(cx), y: y(cy) },
        Command::Drag { x1, y1, x2, y2 } => Command::Drag { x1: x(x1), y1: y(y1), x2: x(x2), y2: y(y2) },
        Command::Scroll { x: cx, y: cy, dx, dy } => Command::Scroll { x: x(cx), y: y(cy), dx, dy },
        Command::Point { x: cx, y: cy, label } => Command::Point { x: x(cx), y: y(cy), label },
        Command::Inspect { x: cx, y: cy, w: cw, h: ch } => Command::Inspect { x: x(cx), y: y(cy), w: sx(cw), h: sy(ch) },
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Command { parse_command(s).unwrap_or_else(|| panic!("failed to parse: {s}")) }

    #[test]
    fn parses_basic_input_commands() {
        assert_eq!(p("move 100 200"), Command::Move { x: 100, y: 200 });
        assert_eq!(p("click 10 20"), Command::Click { x: 10, y: 20, button: MouseButton::Left, count: 1 });
        assert_eq!(p("click 203,190"), Command::Click { x: 203, y: 190, button: MouseButton::Left, count: 1 });
        assert_eq!(p("click (203, 190) left"), Command::Click { x: 203, y: 190, button: MouseButton::Left, count: 1 });
        assert_eq!(p("drag (1, 2) (3, 4)"), Command::Drag { x1: 1, y1: 2, x2: 3, y2: 4 });
        assert_eq!(p("circle 50, 60, 20 \"脸（笑）\""), Command::Draw(DrawOp::Circle { x: 50.0, y: 60.0, r: 20.0, label: Some("脸（笑）".into()), element: None }));
        assert_eq!(p("click 10 20 right x2"), Command::Click { x: 10, y: 20, button: MouseButton::Right, count: 2 });
        assert_eq!(p("double 5 6"), Command::Double { x: 5, y: 6 });
        assert_eq!(p("drag 1 2 3 4"), Command::Drag { x1: 1, y1: 2, x2: 3, y2: 4 });
        assert_eq!(p("scroll 500 400 0 -480"), Command::Scroll { x: 500, y: 400, dx: 0, dy: -480 });
        assert_eq!(p("press ctrl+shift+tab"), Command::Press { keys: vec!["ctrl".into(), "shift".into(), "tab".into()] });
        assert_eq!(p("press return"), Command::Press { keys: vec!["enter".into()] });
        assert_eq!(p("press arrowleft"), Command::Press { keys: vec!["left".into()] });
        assert_eq!(p("press ArrowUp"), Command::Press { keys: vec!["up".into()] });
        assert_eq!(p("press cmd+arrowdown"), Command::Press { keys: vec!["cmd".into(), "down".into()] });
        assert_eq!(p("press pgdn"), Command::Press { keys: vec!["pagedown".into()] });
        assert_eq!(p("hold cmd"), Command::HoldKey { key: "cmd".into() });
        assert_eq!(p("release cmd"), Command::ReleaseKey { key: "cmd".into() });
        assert_eq!(p("hold mouse right"), Command::HoldMouse { button: MouseButton::Right });
        assert_eq!(p("release mouse"), Command::ReleaseMouse);
        assert_eq!(p("wait 1500"), Command::Wait { ms: 1500 });
    }

    #[test]
    fn parses_chinese_quoted_text_and_escapes() {
        assert_eq!(p("type \"你好，世界！\""), Command::Type { text: "你好，世界！".into() });
        assert_eq!(p("type \"她說\\\"走吧\\\"\\n第二行\""), Command::Type { text: "她說\"走吧\"\n第二行".into() });
        assert_eq!(p("say \"已经帮你打开微信\""), Command::Say { text: "已经帮你打开微信".into() });
        assert_eq!(p("done \"已发送消息\""), Command::Done { summary: "已发送消息".into() });
        assert_eq!(p("type 你好"), Command::Type { text: "你好".into() });
        assert_eq!(p("note \"邮件署名：此致，张三\""), Command::Note { text: "邮件署名：此致，张三".into() });
    }

    #[test]
    fn parses_elements_open_inspect_and_tasks() {
        assert_eq!(p("press #2"), Command::PressElement { n: 2 });
        assert_eq!(p("focus #0"), Command::FocusElement { n: 0 });
        assert_eq!(p("type #3 \"会议纪要\""), Command::TypeElement { n: 3, text: "会议纪要".into() });
        assert_eq!(p("open \"微信\""), Command::Open { target: "微信".into() });
        assert_eq!(p("open 下载"), Command::Open { target: "下载".into() });
        assert_eq!(p("open https://www.bilibili.com"), Command::Open { target: "https://www.bilibili.com".into() });
        assert_eq!(p("inspect 100 100 400 300"), Command::Inspect { x: 100, y: 100, w: 400, h: 300 });
        assert_eq!(p("task add \"整理桌面\""), Command::TaskAdd { text: "整理桌面".into() });
        assert_eq!(p("task activate t3"), Command::TaskActivate { id: "t3".into() });
        assert_eq!(p("task done t3"), Command::TaskDone { id: "t3".into() });
    }

    #[test]
    fn parses_point_and_draw_grammar() {
        assert_eq!(p("point 300 400 \"发送按钮\""), Command::Point { x: 300, y: 400, label: Some("发送按钮".into()) });
        assert_eq!(p("point \"点击登录按钮\""), Command::PointDescribe { text: "点击登录按钮".into() });
        assert_eq!(p("box 10 20 100 50 \"这里\""), Command::Draw(DrawOp::Box { x: 10.0, y: 20.0, w: 100.0, h: 50.0, label: Some("这里".into()), element: None }));
        assert_eq!(p("highlight #2 \"发送\""), Command::Draw(DrawOp::Box { x: 0.0, y: 0.0, w: 0.0, h: 0.0, label: Some("发送".into()), element: Some(2) }));
        assert_eq!(p("circle 50 60 20"), Command::Draw(DrawOp::Circle { x: 50.0, y: 60.0, r: 20.0, label: None, element: None }));
        assert_eq!(p("ellipse 10 10 100 40 \"区域\""), Command::Draw(DrawOp::Ellipse { x: 10.0, y: 10.0, w: 100.0, h: 40.0, label: Some("区域".into()), element: None }));
        assert_eq!(p("line 0 0 100 100"), Command::Draw(DrawOp::Line { x1: 0.0, y1: 0.0, x2: 100.0, y2: 100.0 }));
        assert_eq!(p("arrow 0 0 100 100 \"看这里\""), Command::Draw(DrawOp::Arrow { x1: 0.0, y1: 0.0, x2: 100.0, y2: 100.0, label: Some("看这里".into()), element: None }));
        assert_eq!(p("arrow #4 \"入口\""), Command::Draw(DrawOp::Arrow { x1: 0.0, y1: 0.0, x2: 0.0, y2: 0.0, label: Some("入口".into()), element: Some(4) }));
        assert_eq!(p("stroke 1 2 3 4 5 6"), Command::Draw(DrawOp::Stroke { points: vec![[1.0, 2.0], [3.0, 4.0], [5.0, 6.0]] }));
        assert_eq!(p("step 1 100 120 \"先点这里\""), Command::Draw(DrawOp::Step { k: 1, x: 100.0, y: 120.0, label: Some("先点这里".into()), element: None }));
        assert_eq!(p("step 2 #3"), Command::Draw(DrawOp::Step { k: 2, x: 0.0, y: 0.0, label: None, element: Some(3) }));
        assert_eq!(p("label 10 20 \"说明\""), Command::Draw(DrawOp::Label { x: 10.0, y: 20.0, text: "说明".into(), element: None }));
        assert_eq!(p("card 40 60 \"第一步：打开设置\\n第二步：点隐私\""), Command::Draw(DrawOp::Card { x: 40.0, y: 60.0, text: "第一步：打开设置\n第二步：点隐私".into(), element: None }));
        assert_eq!(p("clear"), Command::Draw(DrawOp::Clear));
    }

    #[test]
    fn rejects_garbage_and_accepts_only_known_lines() {
        assert!(parse_command("").is_none());
        assert!(parse_command("hello world").is_none());
        assert!(parse_command("click 10").is_none());
        assert!(parse_command("stroke 1 2 3").is_none());
        assert!(parse_command("step 0 1 2").is_none());
    }

    #[test]
    fn extracts_command_lines_from_model_chunks() {
        let chunk = "好的，我来操作：\n```\nmove 100 200\n```\n1. click 100 200\n- type \"你好\"\n// 注释\nnot a command\nsay \"正在打开\"\n";
        let lines = parse_lines(chunk);
        assert_eq!(lines, vec!["move 100 200", "click 100 200", "type \"你好\"", "say \"正在打开\""]);
        assert!(parse_lines("```").is_empty());
    }

    #[test]
    fn acting_classification_matches_modes() {
        assert!(p("click 1 2").is_acting());
        assert!(p("type \"hi\"").is_acting());
        assert!(p("open \"微信\"").is_acting());
        assert!(!p("say \"hi\"").is_acting());
        assert!(!p("done \"ok\"").is_acting());
        assert!(!p("box 1 2 3 4").is_acting());
        assert!(!p("point 1 2 \"x\"").is_acting());
        assert!(!p("wait 100").is_acting());
    }

    #[test]
    fn converts_norm1000_coordinates_to_frame_pixels_but_keeps_scroll_deltas() {
        let p = |l: &str| command_to_pixels(parse_command(l).unwrap(), 1280, 804);
        assert!(matches!(p("click 345 883"), Command::Click { x: 442, y: 710, .. }));
        assert!(matches!(p("scroll 400 500 0 600"), Command::Scroll { x: 512, y: 402, dx: 0, dy: 600 }));
        assert!(matches!(p("double 1000 1000"), Command::Double { x: 1279, y: 803 }));
        assert!(matches!(p("press #3"), Command::PressElement { n: 3 }));
    }
}
