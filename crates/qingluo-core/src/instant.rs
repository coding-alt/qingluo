use crate::apps::{resolve_open, OpenResolution};
use crate::commands::Command;
use crate::types::{MouseButton, OsKind};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstantMatch {
    pub label: String,
    pub commands: Vec<Command>,
    /// If set, this match can be repeated ("再来一次") within 15 seconds.
    pub repeat: Option<ScrollSpec>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScrollSpec { pub x: i32, pub y: i32, pub dx: i32, pub dy: i32 }

#[derive(Debug, Clone)]
struct LastScroll { spec: ScrollSpec, at_ms: i64 }

#[derive(Debug, Default)]
pub struct InstantParser {
    last: Option<LastScroll>,
}

const REPEAT_WINDOW_MS: i64 = 15_000;

fn cn_num(s: &str) -> Option<i64> {
    let s = s.trim();
    if let Ok(n) = s.parse::<i64>() { return Some(n); }
    let digit = |c: char| -> Option<i64> {
        match c { '零' | '〇' => Some(0), '一' => Some(1), '二' | '两' => Some(2), '三' => Some(3), '四' => Some(4), '五' => Some(5), '六' => Some(6), '七' => Some(7), '八' => Some(8), '九' => Some(9), _ => None }
    };
    let chars: Vec<char> = s.chars().collect();
    if chars.is_empty() { return None; }
    if !chars.contains(&'十') {
        if chars.len() == 1 { return digit(chars[0]); }
        // e.g. 二三 not valid
        return None;
    }
    let pos = chars.iter().position(|c| *c == '十')?;
    let tens = if pos == 0 { 1 } else { digit(chars[pos - 1])? };
    let ones = if pos + 1 < chars.len() { digit(chars[pos + 1])? } else { 0 };
    if pos > 1 || pos + 2 < chars.len() { return None; }
    Some(tens * 10 + ones)
}

fn strip_polite(mut s: &str) -> &str {
    s = s.trim();
    loop {
        let before = s;
        for p in ["小落", "轻落", "你好", "嗯", "那个", "请帮我", "帮我", "请你", "请", "麻烦", "能不能", "可以", "给我"] {
            if let Some(r) = s.strip_prefix(p) {
                let r = r.trim_start_matches(|c: char| c == '，' || c == ',' || c == ' ' || c == '：' || c == '、');
                if !r.is_empty() { s = r; }
            }
        }
        if s == before { break; }
    }
    let mut out = s;
    loop {
        let before = out;
        for suf in ["。", "！", "!", "？", "?", " ", "吧", "呀", "啊", "哦", "呗", "谢谢", "好吗"] {
            if let Some(r) = out.strip_suffix(suf) { out = r; }
        }
        if out == before { break; }
    }
    out.trim()
}

fn pointer_or_center(pointer: Option<(i32, i32)>, viewport: (u32, u32)) -> (i32, i32) {
    pointer.unwrap_or((viewport.0 as i32 / 2, viewport.1 as i32 / 2))
}

fn clamp_xy(x: i32, y: i32, viewport: (u32, u32)) -> (i32, i32) {
    (x.clamp(0, viewport.0.saturating_sub(1) as i32), y.clamp(0, viewport.1.saturating_sub(1) as i32))
}

fn normalize_key_word(w: &str) -> String {
    match w.to_ascii_lowercase().as_str() {
        "command" | "cmd" | "⌘" | "super" | "win" | "windows键" | "win键" => "cmd".into(),
        "ctrl" | "control" => "ctrl".into(),
        "alt" | "option" | "⌥" => "alt".into(),
        "shift" => "shift".into(),
        "回车" | "回车键" | "return" | "enter" => "enter".into(),
        "空格" | "空格键" | "space" => "space".into(),
        "退格" | "退格键" | "backspace" => "backspace".into(),
        "删除键" | "delete" | "del" => "delete".into(),
        "退出键" | "esc" | "escape" => "esc".into(),
        "tab键" | "制表键" | "tab" => "tab".into(),
        "向上" | "上" | "上箭头" | "up" => "up".into(),
        "向下" | "下" | "下箭头" | "down" => "down".into(),
        "向左" | "左" | "左箭头" | "left" => "left".into(),
        "向右" | "右" | "右箭头" | "right" => "right".into(),
        "加" => "=".into(),
        "减" => "-".into(),
        other => other.to_string(),
    }
}

fn parse_explicit_press(rest: &str) -> Option<Vec<String>> {
    let r = rest.trim();
    if r.is_empty() { return None; }
    // allow "Ctrl + C" spacing
    let compact: String = r.chars().filter(|c| !c.is_whitespace()).collect();
    let parts: Vec<String> = if compact.contains('+') {
        compact.split('+').filter(|p| !p.is_empty()).map(normalize_key_word).collect()
    } else {
        // "ctrl c" or single named key
        let ws: Vec<&str> = r.split_whitespace().collect();
        if ws.len() == 1 { vec![normalize_key_word(ws[0])] } else { ws.iter().map(|w| normalize_key_word(w)).collect() }
    };
    if parts.is_empty() { return None; }
    const KNOWN: &[&str] = &["cmd", "ctrl", "alt", "shift", "enter", "space", "backspace", "delete", "esc", "tab", "up", "down", "left", "right", "home", "end", "pageup", "pagedown", "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12", "=", "-", "+", "[", "]", ",", ".", "/", "\\", ";", "'", "`"];
    let ok = parts.iter().all(|p| KNOWN.contains(&p.as_str()) || (p.chars().count() == 1 && p.chars().all(|c| c.is_ascii_alphanumeric())));
    if ok { Some(parts) } else { None }
}

fn parse_type_text(rest: &str) -> Option<String> {
    let r = rest.trim();
    let r = r.strip_prefix('：').or_else(|| r.strip_prefix(':')).unwrap_or(r).trim();
    if r.is_empty() { return None; }
    if r.starts_with('"') || r.starts_with('“') {
        let close = if r.starts_with('“') { '”' } else { '"' };
        let inner: String = r.chars().skip(1).take_while(|c| *c != close).collect();
        if !inner.is_empty() { return Some(inner); }
    }
    let trimmed = r.trim_end_matches(|c: char| c == '吧' || c == '。' || c == '！').trim();
    if trimmed.is_empty() { None } else { Some(trimmed.to_string()) }
}

impl InstantParser {
    pub fn new() -> Self { Self::default() }

    pub fn match_text(
        &mut self,
        raw: &str,
        viewport: (u32, u32),
        pointer: Option<(i32, i32)>,
        os: OsKind,
        now_ms: i64,
    ) -> Option<InstantMatch> {
        let text = strip_polite(raw);
        if text.is_empty() { return None; }
        let vw = viewport.0.max(1) as i32;
        let vh = viewport.1.max(1) as i32;
        let page = (vh as f64 * 0.8).round() as i32;
        let center = (vw / 2, vh / 2);

        // --- routine run ---
        for p in ["运行例程", "运行例程：", "执行例程", "跑一下例程", "run"] {
            if let Some(r) = text.strip_prefix(p) {
                let name = r.trim().trim_matches(|c| c == '「' || c == '」' || c == '"' || c == '“' || c == '”' || c == ' ');
                if !name.is_empty() {
                    return Some(InstantMatch { label: format!("运行例程「{name}」"), commands: vec![Command::Open { target: format!("routine:{name}") }], repeat: None });
                }
            }
        }

        // --- repeat ---
        if ["再来一次", "再来一遍", "再试一次", "重复一次", "重复", "again", "one more time"].contains(&text) {
            if let Some(last) = &self.last {
                if now_ms - last.at_ms <= REPEAT_WINDOW_MS {
                    let (x, y) = clamp_xy(last.spec.x, last.spec.y, viewport);
                    let spec = ScrollSpec { x, y, ..last.spec };
                    self.last = Some(LastScroll { spec, at_ms: now_ms });
                    return Some(InstantMatch { label: "再滚一屏".into(), commands: vec![Command::Scroll { x: spec.x, y: spec.y, dx: spec.dx, dy: spec.dy }], repeat: Some(spec) });
                }
            }
            return None;
        }
        if ["多一点", "再多一点", "多滚一点", "多翻一点", "再滚一点", "再来一点", "少一点", "再少一点", "少来一点"].contains(&text) {
            let last = self.last.as_ref().filter(|l| now_ms - l.at_ms <= REPEAT_WINDOW_MS)?;
            // "多一点" = one and a half times the last scroll; "少一点" = half of it.
            let mult = if text.contains("多") { 1.5 } else { 0.5 };
            let dy = ((last.spec.dy as f64) * mult).round() as i32;
            let dy = if dy == 0 { last.spec.dy } else { dy };
            let spec = ScrollSpec { x: last.spec.x, y: last.spec.y, dx: 0, dy };
            self.last = Some(LastScroll { spec, at_ms: now_ms });
            return Some(InstantMatch { label: if text.contains("多") { "再多滚一点".into() } else { "少滚一点".into() }, commands: vec![Command::Scroll { x: spec.x, y: spec.y, dx: 0, dy }], repeat: Some(spec) });
        }

        // --- scroll ---
        let dirs: [(&str, i32); 2] = [("下", 1), ("上", -1)];
        let starts = ["往", "向", "朝", "向下", "向上"];
        for (d, sign) in dirs {
            for verb in ["滚", "滚动", "滑", "滑动", "翻", "拉"] {
                let mut matched_tail: Option<String> = None;
                for st in starts {
                    let prefix = format!("{st}{d}{verb}");
                    if let Some(tail) = text.strip_prefix(&prefix) { matched_tail = Some(tail.to_string()); break; }
                }
                if matched_tail.is_none() {
                    // "滚到底", "滚到顶部" handled below
                }
                if let Some(tail) = matched_tail {
                    let tail = tail.trim().trim_start_matches('动').trim();
                    let dy_mul = scroll_amount(tail, d, page)?;
                    let (x, y) = clamp_xy(pointer_or_center(pointer, viewport).0, pointer_or_center(pointer, viewport).1, viewport);
                    let spec = ScrollSpec { x, y, dx: 0, dy: dy_mul };
                    self.last = Some(LastScroll { spec, at_ms: now_ms });
                    return Some(InstantMatch { label: if sign > 0 { "向下滚动".into() } else { "向上滚动".into() }, commands: vec![Command::Scroll { x, y, dx: 0, dy: dy_mul }], repeat: Some(spec) });
                }
            }
            // "往下滚" without amount was covered? prefix includes verb then tail empty.
        }
        if ["滚到底", "滚到底部", "滑到底", "去底部", "到最下面", "拉到最下面", "滚到最底下"].contains(&text) {
            let (x, y) = clamp_xy(center.0, center.1, viewport);
            let dy = vh * 5;
            let spec = ScrollSpec { x, y, dx: 0, dy };
            self.last = Some(LastScroll { spec, at_ms: now_ms });
            return Some(InstantMatch { label: "滚动到底部".into(), commands: vec![Command::Scroll { x, y, dx: 0, dy }], repeat: Some(spec) });
        }
        if ["滚到顶", "回到顶部", "去顶部", "到最上面", "滚到最上面", "拉到最上面"].contains(&text) {
            let (x, y) = clamp_xy(center.0, center.1, viewport);
            let dy = -(vh * 5);
            let spec = ScrollSpec { x, y, dx: 0, dy };
            self.last = Some(LastScroll { spec, at_ms: now_ms });
            return Some(InstantMatch { label: "滚动到顶部".into(), commands: vec![Command::Scroll { x, y, dx: 0, dy }], repeat: Some(spec) });
        }
        if ["翻页", "下一页", "翻到下一页", "下翻一页", "看下一页"].contains(&text) {
            let (x, y) = clamp_xy(center.0, center.1, viewport);
            let dy = page;
            let spec = ScrollSpec { x, y, dx: 0, dy };
            self.last = Some(LastScroll { spec, at_ms: now_ms });
            return Some(InstantMatch { label: "向下翻一页".into(), commands: vec![Command::Scroll { x, y, dx: 0, dy }], repeat: Some(spec) });
        }
        if ["上一页", "翻到上一页", "上翻一页", "看上一页"].contains(&text) {
            let (x, y) = clamp_xy(center.0, center.1, viewport);
            let dy = -page;
            let spec = ScrollSpec { x, y, dx: 0, dy };
            self.last = Some(LastScroll { spec, at_ms: now_ms });
            return Some(InstantMatch { label: "向上翻一页".into(), commands: vec![Command::Scroll { x, y, dx: 0, dy }], repeat: Some(spec) });
        }

        // --- tabs / zoom ---
        let primary = os.primary_mod().to_string();
        if ["下一个标签页", "下一个标签", "下一个tab", "下个标签页", "切换到下一个标签页", "下一个页面标签"].contains(&text) {
            return Some(InstantMatch { label: "切换到下一个标签页".into(), commands: vec![Command::Press { keys: vec!["ctrl".into(), "tab".into()] }], repeat: None });
        }
        if ["上一个标签页", "上一个标签", "上一个tab", "上个标签页", "切换到上一个标签页", "前一个标签页"].contains(&text) {
            return Some(InstantMatch { label: "切换到上一个标签页".into(), commands: vec![Command::Press { keys: vec!["ctrl".into(), "shift".into(), "tab".into()] }], repeat: None });
        }
        if ["放大", "放大一点", "放大页面", "放大网页", "放大字体", "zoom in"].contains(&text) {
            return Some(InstantMatch { label: "放大".into(), commands: vec![Command::Press { keys: vec![primary, "=".into()] }], repeat: None });
        }
        if ["缩小", "缩小一点", "缩小页面", "缩小网页", "缩小字体", "zoom out"].contains(&text) {
            return Some(InstantMatch { label: "缩小".into(), commands: vec![Command::Press { keys: vec![primary, "-".into()] }], repeat: None });
        }
        if ["恢复原始大小", "恢复缩放", "原始大小", "重置缩放"].contains(&text) {
            return Some(InstantMatch { label: "恢复原始大小".into(), commands: vec![Command::Press { keys: vec![primary, "0".into()] }], repeat: None });
        }

        // --- explicit press ---
        for p in ["按下", "按一下", "按"] {
            if let Some(rest) = text.strip_prefix(p) {
                if let Some(keys) = parse_explicit_press(rest) {
                    let keys = if os == OsKind::Windows { keys.into_iter().map(|k| if k == "cmd" { "ctrl".to_string() } else { k }).collect() } else { keys };
                    return Some(InstantMatch { label: format!("按键 {}", keys.join("+")), commands: vec![Command::Press { keys }], repeat: None });
                }
            }
        }

        // --- click family ---
        if ["点这里", "点一下", "点一下这里", "点击", "点击这里", "单击", "点它", "点一下它", "帮我点一下", "click"].contains(&text) {
            let (x, y) = pointer_or_center(pointer, viewport);
            return Some(InstantMatch { label: "点击当前位置".into(), commands: vec![Command::Click { x, y, button: MouseButton::Left, count: 1 }], repeat: None });
        }
        if ["双击", "双击这里", "双击它", "double click"].contains(&text) {
            let (x, y) = pointer_or_center(pointer, viewport);
            return Some(InstantMatch { label: "双击当前位置".into(), commands: vec![Command::Double { x, y }], repeat: None });
        }
        if ["右键", "右键点击", "点右键", "右键单击", "right click"].contains(&text) {
            let (x, y) = pointer_or_center(pointer, viewport);
            return Some(InstantMatch { label: "右键点击当前位置".into(), commands: vec![Command::Click { x, y, button: MouseButton::Right, count: 1 }], repeat: None });
        }

        // --- type text ---
        for p in ["输入文字", "输入文本", "输入", "键入", "打字"] {
            if let Some(rest) = text.strip_prefix(p) {
                if let Some(t) = parse_type_text(rest) {
                    return Some(InstantMatch { label: format!("输入「{t}」"), commands: vec![Command::Type { text: t }], repeat: None });
                }
            }
        }

        // --- open app / folder / url / search ---
        for p in ["打开", "启动", "开启", "op"] {
            if p == "op" { continue; }
            if let Some(rest) = text.strip_prefix(p) {
                let rest = rest.trim();
                if rest.is_empty() { return None; }
                match resolve_open(rest, os) {
                    OpenResolution::App { display, .. } => {
                        return Some(InstantMatch { label: format!("打开{display}"), commands: vec![Command::Open { target: display }], repeat: None });
                    }
                    OpenResolution::Folder { label, path } => {
                        return Some(InstantMatch { label: format!("打开{label}文件夹"), commands: vec![Command::Open { target: path }], repeat: None });
                    }
                    OpenResolution::Url { url } => {
                        return Some(InstantMatch { label: format!("打开 {url}"), commands: vec![Command::Open { target: url }], repeat: None });
                    }
                    OpenResolution::Mailto { target } => {
                        return Some(InstantMatch { label: "写邮件".into(), commands: vec![Command::Open { target }], repeat: None });
                    }
                    OpenResolution::Search { url, site } => {
                        return Some(InstantMatch { label: format!("用{site}搜索"), commands: vec![Command::Open { target: url }], repeat: None });
                    }
                    OpenResolution::Unknown { .. } => return None,
                }
            }
        }
        // bare site search like "百度搜索 天气" / "B站搜 猫"
        match resolve_open(text, os) {
            OpenResolution::Search { url, site } => return Some(InstantMatch { label: format!("用{site}搜索"), commands: vec![Command::Open { target: url }], repeat: None }),
            _ => {}
        }

        None
    }

    pub fn clear_repeat(&mut self) { self.last = None; }
}

/// Returns dy in pixels (positive = down). None if the tail isn't a recognized scroll amount.
fn scroll_amount(tail: &str, dir: &str, page: i32) -> Option<i32> {
    let sign = if dir == "下" { 1 } else { -1 };
    let t = tail.trim().trim_start_matches(|c: char| c == ' ' || c == '，' || c == ',');
    let t = t.trim_end_matches(|c: char| c == '吧' || c == '。' || c == '！' || c == '呀');
    if t.is_empty() || t == "一下" || t == "一屏" || t == "屏" { return Some(sign * page); }
    if t == "一点" || t == "一点点" || t == "一些" || t == "一小段" || t == "一小屏" || t == "半屏" || t == "半页" {
        let d = if t == "一点" || t == "一点点" || t == "一些" { page / 2 } else if t == "一小屏" { page / 3 } else { page };
        return Some(sign * d.max(80));
    }
    let t = t.strip_suffix("屏").or_else(|| t.strip_suffix("页")).or_else(|| t.strip_suffix("次")).or_else(|| t.strip_suffix("下")).unwrap_or(t);
    let n = cn_num(t)?;
    if n <= 0 || n > 50 { return None; }
    Some(sign * page * n as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(text: &str) -> Option<InstantMatch> {
        InstantParser::new().match_text(text, (1280, 720), Some((400, 300)), OsKind::Windows, 1_000)
    }
    fn cmds(text: &str) -> Vec<Command> { m(text).unwrap_or_else(|| panic!("no instant match: {text}")).commands }

    #[test]
    fn scroll_chinese_with_numbers_and_politeness() {
        assert_eq!(cmds("往下滚一屏"), vec![Command::Scroll { x: 400, y: 300, dx: 0, dy: 576 }]);
        assert_eq!(cmds("小落，帮我向下滚动三屏"), vec![Command::Scroll { x: 400, y: 300, dx: 0, dy: 1728 }]);
        assert_eq!(cmds("往上滚一点")[0], Command::Scroll { x: 400, y: 300, dx: 0, dy: -288 });
        assert_eq!(cmds("滚到底"), vec![Command::Scroll { x: 640, y: 360, dx: 0, dy: 3600 }]);
        assert_eq!(cmds("翻页"), vec![Command::Scroll { x: 640, y: 360, dx: 0, dy: 576 }]);
        assert!(m("打开冰箱").is_none());
    }

    #[test]
    fn repeat_and_more_within_fifteen_seconds() {
        let mut p = InstantParser::new();
        let first = p.match_text("往下滚一屏", (1280, 720), Some((100, 100)), OsKind::MacOs, 10_000).unwrap();
        assert_eq!(first.commands[0], Command::Scroll { x: 100, y: 100, dx: 0, dy: 576 });
        let again = p.match_text("再来一次", (1280, 720), Some((100, 100)), OsKind::MacOs, 20_000).unwrap();
        assert_eq!(again.commands[0], Command::Scroll { x: 100, y: 100, dx: 0, dy: 576 });
        let more = p.match_text("多一点", (1280, 720), Some((100, 100)), OsKind::MacOs, 25_000).unwrap();
        assert_eq!(more.commands[0], Command::Scroll { x: 100, y: 100, dx: 0, dy: 864 });
        let less = p.match_text("少一点", (1280, 720), Some((100, 100)), OsKind::MacOs, 26_000).unwrap();
        assert_eq!(less.commands[0], Command::Scroll { x: 100, y: 100, dx: 0, dy: 432 });
        assert!(p.match_text("再来一次", (1280, 720), Some((100, 100)), OsKind::MacOs, 50_000).is_none());
    }

    #[test]
    fn tabs_zoom_and_explicit_press() {
        assert_eq!(cmds("下一个标签页"), vec![Command::Press { keys: vec!["ctrl".into(), "tab".into()] }]);
        assert_eq!(cmds("上一个标签页"), vec![Command::Press { keys: vec!["ctrl".into(), "shift".into(), "tab".into()] }]);
        assert_eq!(cmds("放大"), vec![Command::Press { keys: vec!["ctrl".into(), "=".into()] }]);
        let mac = InstantParser::new().match_text("缩小", (1280, 720), None, OsKind::MacOs, 1).unwrap();
        assert_eq!(mac.commands, vec![Command::Press { keys: vec!["cmd".into(), "-".into()] }]);
        assert_eq!(cmds("按 Ctrl+C"), vec![Command::Press { keys: vec!["ctrl".into(), "c".into()] }]);
        assert_eq!(cmds("按下回车"), vec![Command::Press { keys: vec!["enter".into()] }]);
        assert_eq!(cmds("按 Ctrl + Shift + T"), vec![Command::Press { keys: vec!["ctrl".into(), "shift".into(), "t".into()] }]);
    }

    #[test]
    fn click_type_and_open_family() {
        assert_eq!(cmds("点这里"), vec![Command::Click { x: 400, y: 300, button: MouseButton::Left, count: 1 }]);
        assert_eq!(cmds("双击"), vec![Command::Double { x: 400, y: 300 }]);
        assert_eq!(cmds("右键"), vec![Command::Click { x: 400, y: 300, button: MouseButton::Right, count: 1 }]);
        assert_eq!(cmds("输入 你好，世界"), vec![Command::Type { text: "你好，世界".into() }]);
        assert_eq!(cmds("输入“明天见”"), vec![Command::Type { text: "明天见".into() }]);
        assert_eq!(cmds("打开微信"), vec![Command::Open { target: "微信".into() }]);
        assert_eq!(cmds("打开B站"), vec![Command::Open { target: "哔哩哔哩".into() }]);
        assert_eq!(cmds("打开 example.com"), vec![Command::Open { target: "https://example.com".into() }]);
        match &cmds("B站搜索 猫")[0] {
            Command::Open { target } => assert!(target.starts_with("https://search.bilibili.com/all?keyword=%E7%8C%AB")),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn routine_run_maps_to_routine_open() {
        assert_eq!(cmds("运行例程 每日签到"), vec![Command::Open { target: "routine:每日签到".into() }]);
        assert!(m("运行例程").is_none());
    }
}
