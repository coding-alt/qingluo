use crate::types::{AxElement, OcrLine};

#[derive(Debug, Clone, PartialEq)]
pub struct Located {
    pub x: f64,
    pub y: f64,
    pub label: String,
    pub via: String,
}

const FILLERS: &[&str] = &["请", "帮我", "点击", "点一下", "点开", "按下", "按钮", "这里", "那个", "这个", "一下", "上面的", "里的", "按钮上", "图标", "选项", "标签"];

/// Normalize Chinese/English text for fuzzy matching: drop spaces, punctuation and accelerator markers.
pub fn normalize_text(s: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let mut out = String::new();
    let mut depth = 0i32;
    for c in lower.chars() {
        match c {
            '(' | '（' => { depth += 1; continue; }
            ')' | '）' => { depth = (depth - 1).max(0); continue; }
            _ => {}
        }
        if depth > 0 { continue; }
        if c.is_whitespace() || c.is_ascii_punctuation() { continue; }
        if matches!(c, '，' | '。' | '、' | '！' | '？' | '：' | '；' | '“' | '”' | '「' | '」' | '…' | '·') { continue; }
        out.push(c);
    }
    out
}

fn strip_fillers(s: &str) -> String {
    let mut out = s.to_string();
    for f in FILLERS {
        out = out.replace(f, "");
    }
    out
}

fn score(desc: &str, candidate: &str, is_ax: bool) -> f64 {
    let d = normalize_text(desc);
    let c = normalize_text(candidate);
    if d.is_empty() || c.is_empty() { return 0.0; }
    let mut s = if d == c {
        100.0
    } else if c.contains(&d) {
        70.0 + 20.0 * (d.chars().count() as f64 / c.chars().count() as f64)
    } else if d.contains(&c) && c.chars().count() >= 2 {
        55.0 + 15.0 * (c.chars().count() as f64 / d.chars().count() as f64)
    } else {
        // character overlap for OCR noise
        let common = c.chars().filter(|ch| d.contains(*ch)).count();
        let ratio = common as f64 / d.chars().count().max(1) as f64;
        if ratio >= 0.75 { 40.0 * ratio } else { 0.0 }
    };
    if is_ax && s > 0.0 { s += 5.0; }
    s
}

/// Locate a described target using accessibility elements first, then OCR lines.
/// Coordinates are frame pixels (center of the matched rect).
pub fn locate_local(description: &str, elements: &[AxElement], ocr: &[OcrLine]) -> Option<Located> {
    let desc = description.trim();
    if desc.is_empty() { return None; }
    let cleaned = strip_fillers(&normalize_text(desc));
    let candidates_desc = if cleaned.is_empty() { desc.to_string() } else { cleaned };

    let mut best: Option<(f64, Located)> = None;
    for e in elements {
        if e.secure || !e.enabled { continue; }
        let Some(f) = e.frame else { continue; };
        for cand in [e.label.as_str(), e.value.as_deref().unwrap_or("")] {
            let sc = score(desc, cand, true).max(score(&candidates_desc, cand, true));
            if sc > 0.0 && best.as_ref().map(|(b, _)| sc > *b).unwrap_or(true) {
                best = Some((sc, Located { x: f[0] + f[2] / 2.0, y: f[1] + f[3] / 2.0, label: e.label.clone(), via: "ax".into() }));
            }
        }
    }
    for line in ocr {
        let sc = score(desc, &line.text, false).max(score(&candidates_desc, &line.text, false));
        if sc > 0.0 && best.as_ref().map(|(b, _)| sc > *b).unwrap_or(true) {
            best = Some((sc, Located { x: line.bbox[0] as f64 + line.bbox[2] as f64 / 2.0, y: line.bbox[1] as f64 + line.bbox[3] as f64 / 2.0, label: line.text.clone(), via: "ocr".into() }));
        }
    }
    best.map(|(_, l)| l)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(i: u32, label: &str, frame: [f64; 4]) -> AxElement {
        AxElement { index: i, role: "按钮".into(), label: label.into(), value: None, frame: Some(frame), secure: false, enabled: true, fingerprint: "x".into() }
    }

    #[test]
    fn normalization_strips_accelerators_punctuation_and_spaces() {
        assert_eq!(normalize_text("发送(&S)"), "发送");
        assert_eq!(normalize_text(" 登 录 （¥39） "), "登录");
        assert_eq!(normalize_text("Hello, World!"), "helloworld");
    }

    #[test]
    fn prefers_accessibility_exact_match_over_ocr() {
        let els = vec![el(0, "发送(S)", [100.0, 100.0, 80.0, 40.0]), el(1, "登录", [10.0, 10.0, 100.0, 30.0])];
        let ocr = vec![OcrLine { text: "发送(S)".into(), confidence: 0.9, bbox: [500, 500, 80, 40] }];
        let r = locate_local("点击发送按钮", &els, &ocr).unwrap();
        assert_eq!(r.via, "ax");
        assert_eq!((r.x, r.y), (140.0, 120.0));
    }

    #[test]
    fn falls_back_to_ocr_and_returns_none_when_absent() {
        let ocr = vec![OcrLine { text: "立即支付".into(), confidence: 0.95, bbox: [300, 400, 100, 40] }];
        let r = locate_local("立即支付", &[], &ocr).unwrap();
        assert_eq!(r.via, "ocr");
        assert_eq!((r.x, r.y), (350.0, 420.0));
        assert!(locate_local("设置头像", &[], &ocr).is_none());
        assert!(locate_local("", &[], &ocr).is_none());
    }

    #[test]
    fn skips_secure_and_disabled_elements() {
        let mut locked = el(0, "确认支付", [0.0, 0.0, 10.0, 10.0]);
        locked.secure = true;
        let mut off = el(1, "确认支付", [5.0, 5.0, 10.0, 10.0]);
        off.enabled = false;
        assert!(locate_local("确认支付", &[locked, off], &[]).is_none());
    }

    #[test]
    fn character_overlap_handles_minor_ocr_noise() {
        let ocr = vec![OcrLine { text: "文付宝".into(), confidence: 0.8, bbox: [0, 0, 40, 20] }];
        let r = locate_local("支付宝", &[], &ocr);
        // 3 chars, 2 overlap => below threshold
        assert!(r.is_none());
    }
}
