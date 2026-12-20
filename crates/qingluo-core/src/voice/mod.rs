//! Voice input: session state machine (partial transcripts, addressing, tap/hold), STT engine
//! selection, and the Core glue that turns speech into tasks.

pub mod apple_speech;
pub mod audio;
pub mod edge_drm;
pub mod edge_tts;
pub mod local_whisper;
pub mod models;
pub mod native_audio;
pub mod stt;
pub mod tts;

use crate::config::{AppConfig, SttConfig, SttEngine as SttEngineKind, TalkStyle};
use crate::core::CoreInner;
use crate::secrets::resolve_secret;
use crate::types::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_util::sync::CancellationToken;

pub use audio::{encode_wav, Vad, VadEvent, TARGET_RATE};
pub use stt::SttEngine;

pub const PARTIAL_INTERVAL_MS: u64 = 1200;
pub const PARTIAL_MIN_AUDIO_MS: u64 = 400;

const WAKE_WORDS: &[&str] = &["你好小落", "你好轻落", "小落小落", "嘿小落", "小落", "轻落", "小落同学"];

const COMMAND_PREFIXES: &[&str] = &[
    "打开", "关闭", "关掉", "点一下", "点击", "点", "双击", "右键", "往下", "往上", "向下", "向上", "滚", "翻页", "下一页", "上一页",
    "放大", "缩小", "输入", "打字", "搜索", "搜一下", "搜", "发送", "发", "按", "回车", "复制", "粘贴", "剪切", "全选", "保存", "刷新",
    "运行", "开始", "停止", "取消", "看看", "帮我看", "看一下", "查一下", "查", "找一下", "找", "告诉我", "念一下", "读一下", "播放", "暂停",
    "把", "给", "帮我", "请", "麻烦", "来一个", "再来", "多一点", "少一点", "下一", "上一", "切换", "新建", "删除", "填", "写上", "记一下",
];

/// Lowercases ASCII, trims and drops surrounding punctuation and fillers.
pub fn normalize_transcript(raw: &str) -> String {
    let t = raw.trim();
    let t = t.trim_matches(|c: char| c.is_whitespace() || matches!(c, '。' | '，' | ',' | '.' | '！' | '!' | '？' | '?' | '；' | ';' | '、'));
    let mut out = String::new();
    let mut last_space = false;
    for ch in t.chars() {
        if ch.is_whitespace() {
            if !last_space && !out.is_empty() { out.push(' '); }
            last_space = true;
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    out.trim().to_string()
}

fn strip_leading_punct(s: &str) -> &str {
    s.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '，' | ',' | '。' | '.' | '：' | ':' | '、' | '!' | '！'))
}

/// Removes the wake word ("小落，", "轻落" etc.) and returns what the user actually asked.
pub fn extract_request(text: &str) -> Option<String> {
    let mut rest = strip_leading_punct(text.trim());
    loop {
        let mut changed = false;
        for w in WAKE_WORDS {
            if let Some(r) = rest.strip_prefix(w) {
                // "小落" inside "小落落" should still consume at most once per loop pass.
                rest = strip_leading_punct(r);
                changed = true;
                break;
            }
        }
        if !changed { break; }
    }
    let rest = rest.trim();
    if rest.is_empty() { None } else { Some(rest.to_string()) }
}

pub fn looks_like_command(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() { return false; }
    if COMMAND_PREFIXES.iter().any(|p| t.starts_with(p)) { return true; }
    t.contains("搜索") || t.contains("帮我") || t.contains("一下") || t.contains('？') || t.contains('?')
}

pub fn is_addressed(text: &str) -> bool {
    WAKE_WORDS.iter().any(|w| text.contains(w)) || looks_like_command(text)
}

/// After an early commit, the final transcript often repeats what was already run. Returns only
/// the new tail beyond the longest common prefix.
pub fn strip_committed(final_text: &str, committed: &str) -> String {
    fn filler(c: char) -> bool { c.is_whitespace() || matches!(c, '，' | ',' | '。' | '.' | '、' | '！' | '!' | '？' | '?' | '：' | ':') }
    let a: Vec<char> = final_text.chars().collect();
    let b: Vec<char> = committed.chars().collect();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if filler(a[i]) { i += 1; continue; }
        if filler(b[j]) { j += 1; continue; }
        if a[i] == b[j] { i += 1; j += 1; } else { break; }
    }
    let tail: String = a[i..].iter().collect();
    strip_leading_punct(tail.trim()).to_string()
}

#[derive(Debug, Clone, PartialEq)]
pub enum SessionAction {
    Finish,
    Commit(String),
}

pub struct VoiceSession {
    pub style: TalkStyle,
    pub vad: Vad,
    partial_interval_ms: u64,
    started_ms: Option<i64>,
    last_partial_ms: i64,
    last_partial_text: String,
    stable: u32,
    committed: String,
    speech_seen: bool,
    pub samples_pushed: usize,
}

impl VoiceSession {
    pub fn new(style: TalkStyle, partial_interval_ms: u64) -> Self {
        Self {
            style,
            vad: Vad::new(0.018, 800),
            partial_interval_ms,
            started_ms: None,
            last_partial_ms: 0,
            last_partial_text: String::new(),
            stable: 0,
            committed: String::new(),
            speech_seen: false,
            samples_pushed: 0,
        }
    }

    pub fn push_audio(&mut self, samples: &[f32], now_ms: i64) -> Vec<SessionAction> {
        if self.started_ms.is_none() { self.started_ms = Some(now_ms); }
        self.samples_pushed += samples.len();
        let ev = self.vad.push(samples);
        if ev == VadEvent::SpeechStart { self.speech_seen = true; }
        let mut out = Vec::new();
        if self.style == TalkStyle::Tap {
            if ev == VadEvent::SpeechEnd && self.speech_seen {
                out.push(SessionAction::Finish);
            } else if !self.speech_seen && now_ms - self.started_ms.unwrap_or(now_ms) > 8000 {
                out.push(SessionAction::Finish);
            }
        }
        out
    }

    pub fn due_partial(&self, now_ms: i64) -> bool {
        self.started_ms.is_some() && (self.last_partial_ms == 0 || now_ms - self.last_partial_ms >= self.partial_interval_ms as i64)
    }

    pub fn on_partial(&mut self, raw: &str, now_ms: i64) -> Option<SessionAction> {
        self.last_partial_ms = now_ms;
        let norm = normalize_transcript(raw);
        if norm.is_empty() { return None; }
        let addressed = is_addressed(&norm);
        let req = extract_request(&norm).unwrap_or_default();
        if addressed && !req.is_empty() && self.committed.is_empty() {
            if norm == self.last_partial_text { self.stable += 1; } else { self.stable = 1; self.last_partial_text = norm.clone(); }
            if self.stable >= 2 {
                self.committed = norm.clone();
                return Some(SessionAction::Commit(req));
            }
        } else {
            self.stable = 0;
            self.last_partial_text = norm;
        }
        None
    }

    /// Returns the request to submit after the final transcription, or None when there is nothing
    /// (or only already-committed material) to run.
    pub fn on_final(&mut self, raw: &str) -> Option<String> {
        let norm = normalize_transcript(raw);
        if norm.is_empty() { return None; }
        if !self.committed.is_empty() {
            let tail = strip_committed(&norm, &self.committed);
            let tail_req = extract_request(&tail).unwrap_or_default();
            if tail_req.is_empty() { return None; }
            self.committed = norm;
            return Some(tail_req);
        }
        if self.style == TalkStyle::Tap && !is_addressed(&norm) { return None; }
        let req = extract_request(&norm)?;
        self.committed = norm;
        Some(req)
    }
}

/// Builds the STT engine described by settings, with actionable Chinese errors.
pub fn build_stt(core: &CoreInner, cfg: &AppConfig) -> Result<Arc<dyn SttEngine>, String> {
    let s = &cfg.stt;
    match s.engine {
        SttEngineKind::Apple => Ok(Arc::new(apple_speech::AppleSpeechStt::new(&s.language)?)),
        SttEngineKind::Cloud => {
            let key = resolve_secret(core.secrets().as_ref(), &s.key_account());
            if key.is_none() && !matches!(s.provider.as_str(), "custom" | "ollama" | "lmstudio") {
                return Err("还没有填写语音识别服务的 API Key。请到「设置 → 语音」填写，或切换为 macOS 自带语音识别。".into());
            }
            Ok(Arc::new(stt::OpenAiCompatStt::new(&s.base_url, key, &s.model)?))
        }
    }
}

static NEXT_TALK_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub struct TalkHandle {
    pub id: u64,
    pub finish: CancellationToken,
    pub cancel: CancellationToken,
    pub stop_audio: Arc<dyn Fn() + Send + Sync>,
    pub style: TalkStyle,
}

/// Clears the talk slot only if it still belongs to `id`; returns true when cleared.
fn clear_talk_if(core: &CoreInner, id: u64) -> bool {
    let mut g = core.talk.lock().unwrap();
    if g.as_ref().map(|h| h.id == id).unwrap_or(false) {
        *g = None;
        true
    } else {
        false
    }
}

fn owns_talk(core: &CoreInner, id: u64) -> bool {
    core.talk.lock().unwrap().as_ref().map(|h| h.id == id).unwrap_or(false)
}

#[derive(Debug, Clone, Copy)]
pub struct TalkTimings {
    pub partial_interval_ms: u64,
    pub partial_min_audio_ms: u64,
}

impl Default for TalkTimings {
    fn default() -> Self { Self { partial_interval_ms: PARTIAL_INTERVAL_MS, partial_min_audio_ms: PARTIAL_MIN_AUDIO_MS } }
}

fn now_ms() -> i64 { chrono::Utc::now().timestamp_millis() }

/// Drives one dictation session: accumulates audio, produces partial transcripts, and submits a task.
pub async fn run_talk_session(core: Arc<CoreInner>, stt: Arc<dyn SttEngine>, cfg: SttConfig, style: TalkStyle, mut rx: UnboundedReceiver<Vec<f32>>, handle: TalkHandle, timings: TalkTimings) {
    let partial_interval = if timings.partial_interval_ms == 0 { 0 } else { stt.partial_interval_ms() };
    let mut session = VoiceSession::new(style, partial_interval);
    let mut samples: Vec<f32> = Vec::new();
    let min_partial_samples = (TARGET_RATE as u64 * timings.partial_min_audio_ms / 1000) as usize;
    let finish = handle.finish.clone();
    let cancel = handle.cancel.clone();
    let mut finished = false;
    let mut discarded = false;

    loop {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => { discarded = true; break; }
            _ = finish.cancelled() => { finished = true; break; }
            chunk = rx.recv() => {
                let Some(chunk) = chunk else { finished = true; break; };
                let actions = session.push_audio(&chunk, now_ms());
                samples.extend_from_slice(&chunk);
                if actions.contains(&SessionAction::Finish) {
                    // Tap mode: silence detected. Flush the last partial stretch to the transcriber.
                    finished = true;
                    break;
                }
                let now = now_ms();
                if session.speech_seen && session.due_partial(now) && samples.len() >= min_partial_samples.min(usize::MAX) && samples.len() > 1600 {
                    let wav = encode_wav(&samples, TARGET_RATE);
                    let partial = tokio::select! {
                        _ = cancel.cancelled() => { discarded = true; break; }
                        _ = finish.cancelled() => { finished = true; break; }
                        r = stt.transcribe(&wav, TARGET_RATE, &cfg.language, &cfg.hotwords) => r,
                    };
                    match partial {
                        Ok(text) => {
                            let norm = normalize_transcript(&text);
                            if !norm.is_empty() {
                                let _ = session.on_partial(&norm, now);
                                core.emit(CoreEvent::TalkState { listening: true, partial: norm.clone() });
                                core.emit(CoreEvent::Transcript { task_id: None, text: norm.clone(), partial: true, source: "voice".into() });
                                if let Some(SessionAction::Commit(req)) = session.on_partial(&norm, now) {
                                    (handle.stop_audio)();
                                    core.emit(CoreEvent::Transcript { task_id: None, text: req.clone(), partial: false, source: "voice".into() });
                                    let owned = clear_talk_if(&core, handle.id);
                                    if !owned { return; }
                                    core.emit(CoreEvent::TalkState { listening: false, partial: req.clone() });
                                    if let Err(e) = core.submit_task(&req, "voice") {
                                        core.emit(CoreEvent::Notice { level: "error".into(), message: e });
                                        core.set_companion(CompanionState::Idle);
                                    }
                                    return;
                                }
                            }
                        }
                        Err(e) => {
                            core.emit(CoreEvent::Notice { level: "warn".into(), message: format!("部分转写暂时失败：{e}") });
                        }
                    }
                }
            }
        }
    }

    (handle.stop_audio)();
    if discarded {
        if clear_talk_if(&core, handle.id) {
            core.emit(CoreEvent::TalkState { listening: false, partial: String::new() });
            if core.companion_state() == CompanionState::Listening { core.set_companion(CompanionState::Idle); }
        }
        return;
    }
    let _ = finished;
    // A newer dictation session may have replaced this one while it was finishing.
    if !owns_talk(&core, handle.id) { return; }
    if handle.cancel.is_cancelled() {
        clear_talk_if(&core, handle.id);
        core.emit(CoreEvent::TalkState { listening: false, partial: String::new() });
        if core.companion_state() == CompanionState::Listening { core.set_companion(CompanionState::Idle); }
        return;
    }

    // Only transcribe when the VAD actually heard speech: Whisper (especially with a hotword initial prompt)
    // fabricates text for pure silence, which would otherwise be submitted as a bogus task.
    let had_speech = session.speech_seen;
    let wav = encode_wav(&samples, TARGET_RATE);
    let final_res = if had_speech && samples.len() > 800 {
        tokio::select! {
            biased;
            _ = handle.cancel.cancelled() => {
                clear_talk_if(&core, handle.id);
                core.emit(CoreEvent::TalkState { listening: false, partial: String::new() });
                if core.companion_state() == CompanionState::Listening { core.set_companion(CompanionState::Idle); }
                return;
            }
            r = stt.transcribe(&wav, TARGET_RATE, &cfg.language, &cfg.hotwords) => r,
        }
    } else { Ok(String::new()) };
    if !clear_talk_if(&core, handle.id) { return; }
    match final_res {
        Ok(text) => {
            let norm = normalize_transcript(&text);
            if !norm.is_empty() {
                core.emit(CoreEvent::Transcript { task_id: None, text: norm.clone(), partial: false, source: "voice".into() });
            }
            core.emit(CoreEvent::TalkState { listening: false, partial: norm.clone() });
            match session.on_final(&norm) {
                Some(req) => {
                    if let Err(e) = core.submit_task(&req, "voice") {
                        core.emit(CoreEvent::Notice { level: "error".into(), message: e });
                        core.set_companion(CompanionState::Idle);
                    }
                }
                None => {
                    let message = if had_speech { "没有听清你要做什么，请再按一次快捷键说一遍。" } else { "没有听到说话声，请再按一次快捷键说一遍。" };
                    core.emit(CoreEvent::Notice { level: "info".into(), message: message.into() });
                    if core.companion_state() == CompanionState::Listening { core.set_companion(CompanionState::Idle); }
                }
            }
        }
        Err(e) => {
            core.emit(CoreEvent::TalkState { listening: false, partial: String::new() });
            core.emit(CoreEvent::Notice { level: "error".into(), message: format!("语音识别失败：{e}") });
            if core.companion_state() == CompanionState::Listening { core.set_companion(CompanionState::Idle); }
        }
    }
}

impl CoreInner {
    /// Starts listening. In hold style the caller stops via `stop_talk()`; in tap style VAD ends it.
    pub fn start_talk(self: &Arc<Self>) -> Result<(), String> {
        if self.talk.lock().unwrap().is_some() {
            self.stop_talk();
        }
        if self.is_live_active() {
            self.stop_live();
        }
        if let Some(f) = self.hooks.lock().unwrap().stop_speaking.clone() { f(); }
        let cfg = self.config();
        let stt = build_stt(self, &cfg)?;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Vec<f32>>();
        let slot: Arc<std::sync::Mutex<Option<audio::RecorderHandle>>> = Arc::new(std::sync::Mutex::new(None));
        let slot_stop = slot.clone();
        let talk_id = NEXT_TALK_ID.fetch_add(1, Ordering::SeqCst);
        let handle = TalkHandle {
            id: talk_id,
            finish: CancellationToken::new(),
            cancel: CancellationToken::new(),
            stop_audio: Arc::new(move || {
                if let Some(r) = slot_stop.lock().unwrap().take() { r.stop(); }
            }),
            style: cfg.talk_style,
        };
        *self.talk.lock().unwrap() = Some(handle.clone());
        self.set_companion(CompanionState::Listening);
        self.emit(CoreEvent::TalkState { listening: true, partial: String::new() });
        let core = self.clone();
        let stt_cfg = cfg.stt.clone();
        tokio::spawn(async move {
            let cleanup = |core: &Arc<CoreInner>| {
                if clear_talk_if(core, talk_id) {
                    core.emit(CoreEvent::TalkState { listening: false, partial: String::new() });
                    if core.companion_state() == CompanionState::Listening { core.set_companion(CompanionState::Idle); }
                }
            };
            let pre_stt = stt.clone();
            let pre = tokio::task::spawn_blocking(move || pre_stt.preflight()).await;
            match pre {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    core.emit(CoreEvent::Notice { level: "error".into(), message: format!("无法开始语音识别：{e}") });
                    cleanup(&core);
                    return;
                }
                Err(e) => {
                    core.emit(CoreEvent::Notice { level: "error".into(), message: format!("语音识别准备失败：{e}") });
                    cleanup(&core);
                    return;
                }
            }
            if handle.finish.is_cancelled() || handle.cancel.is_cancelled() {
                cleanup(&core);
                return;
            }
            match audio::AudioInput::start(Box::new(move |chunk| {
                let _ = tx.send(chunk.to_vec());
            })) {
                Ok(recorder) => { *slot.lock().unwrap() = Some(recorder); }
                Err(e) => {
                    core.emit(CoreEvent::Notice { level: "error".into(), message: format!("无法开始录音：{e}") });
                    cleanup(&core);
                    return;
                }
            }
            run_talk_session(core, stt, stt_cfg, handle.style, rx, handle, TalkTimings::default()).await;
        });
        Ok(())
    }

    /// Finishes dictation: transcribes what was said and submits it.
    pub fn stop_talk(&self) {
        if let Some(h) = self.talk.lock().unwrap().clone() {
            h.finish.cancel();
        }
    }

    /// Abandons dictation without submitting (used by Esc×2).
    pub fn discard_talk(&self) {
        if let Some(h) = self.talk.lock().unwrap().clone() {
            h.cancel.cancel();
        }
    }

    pub fn is_talking(&self) -> bool { self.talk.lock().unwrap().is_some() }

    /// Speaks text immediately (preview in settings, or configured replies).
    pub fn speak_text(&self, text: &str) -> Result<(), String> {
        let f = self.hooks.lock().unwrap().speak.clone().ok_or_else(|| "语音播报尚未就绪。".to_string())?;
        f(text);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::test_support::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn wake_word_extraction_and_addressing() {
        assert_eq!(extract_request("小落，往下滚一屏").as_deref(), Some("往下滚一屏"));
        assert_eq!(extract_request("你好小落 打开微信").as_deref(), Some("打开微信"));
        assert_eq!(extract_request("轻落").as_deref(), None);
        assert_eq!(extract_request("小落。").as_deref(), None);
        assert!(is_addressed("小落，发送消息"));
        assert!(is_addressed("打开微信"));
        assert!(is_addressed("往下滚一屏"));
        assert!(!is_addressed("今天天气怎么样呀"));
        assert_eq!(normalize_transcript("  往下滚一屏。 "), "往下滚一屏");
    }

    #[test]
    fn strip_committed_returns_only_the_new_tail() {
        assert_eq!(strip_committed("小落往下滚一屏然后打开微信", "小落往下滚一屏"), "然后打开微信");
        assert_eq!(strip_committed("小落往下滚一屏", "小落往下滚一屏"), "");
        assert_eq!(strip_committed("小落，往下滚一屏", "小落往下滚一屏"), "");
        assert_eq!(strip_committed("完全不同", "小落"), "完全不同");
    }

    #[test]
    fn hold_session_final_submits_without_wake_word_and_dedupes_early_commit() {
        let mut s = VoiceSession::new(TalkStyle::Hold, 1200);
        assert_eq!(s.on_final("往下滚一屏"), Some("往下滚一屏".into()));
        let mut s2 = VoiceSession::new(TalkStyle::Hold, 1200);
        assert_eq!(s2.on_partial("小落往下滚一屏", 1000), None); // first sighting: not yet stable
        assert_eq!(s2.on_partial("小落往下滚一屏", 2200), Some(SessionAction::Commit("往下滚一屏".into())));
        // Final transcript repeats the committed command plus a new tail.
        assert_eq!(s2.on_final("小落往下滚一屏 然后截图"), Some("然后截图".into()));
        assert_eq!(s2.on_final("小落往下滚一屏"), None);
    }

    #[test]
    fn tap_mode_requires_addressing_and_ends_on_silence() {
        let mut s = VoiceSession::new(TalkStyle::Tap, 1200);
        assert_eq!(s.on_final("嗯嗯好的"), None);
        assert_eq!(s.on_final("小落，打开微信"), Some("打开微信".into()));
        assert_eq!(s.on_final(""), None);
        // Silence detection: 10 chunks of speech (200 ms) then 800 ms of silence.
        let loud = vec![0.3f32; 320];
        let quiet = vec![0.0f32; 320];
        let mut finished = false;
        let mut t = 0;
        for _ in 0..10 { for a in s.push_audio(&loud, t) { if a == SessionAction::Finish { finished = true; } } t += 20; }
        assert!(!finished);
        for _ in 0..45 { for a in s.push_audio(&quiet, t) { if a == SessionAction::Finish { finished = true; } } t += 20; }
        assert!(finished);
        // Tap mode with no speech at all ends after ~8 s.
        let mut s2 = VoiceSession::new(TalkStyle::Tap, 1200);
        let mut fin = false;
        for i in 0..500 { for a in s2.push_audio(&quiet, i * 20) { if a == SessionAction::Finish { fin = true; } } }
        assert!(fin);
    }

    struct FakeStt { calls: AtomicUsize }
    impl SttEngine for FakeStt {
        fn id(&self) -> &'static str { "fake" }
        fn label(&self) -> String { "假转写".into() }
        fn transcribe<'a>(&'a self, _wav: &'a [u8], _rate: u32, _lang: &'a str, _hot: &'a [String]) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send + 'a>> {
            let n = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::pin(async move { Ok(if n == 0 { "小落，往下滚一屏".to_string() } else { "小落往下滚一屏".to_string() }) })
        }
    }

    #[tokio::test]
    async fn run_talk_session_emits_partials_and_submits_task_after_stop() {
        let (core, _p, store, _d) = test_core_with(Mode::DryRun, ScriptedBackend::new(vec![vec!["done \"好的\"".into()]]), |c| { c.talk_style = TalkStyle::Hold; });
        let mut rx_ev = core.subscribe();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Vec<f32>>();
        let handle = TalkHandle { id: NEXT_TALK_ID.fetch_add(1, Ordering::SeqCst), finish: CancellationToken::new(), cancel: CancellationToken::new(), stop_audio: Arc::new(|| {}), style: TalkStyle::Hold };
        *core.talk.lock().unwrap() = Some(handle.clone());
        let cfg = SttConfig { hotwords: vec!["轻落".into()], ..Default::default() };
        let stt: Arc<dyn SttEngine> = Arc::new(FakeStt { calls: AtomicUsize::new(0) });
        let c2 = core.clone();
        let timings = TalkTimings { partial_interval_ms: 0, partial_min_audio_ms: 0 };
        let task = tokio::spawn(async move { run_talk_session(c2, stt, cfg, TalkStyle::Hold, rx, handle, timings).await; });
        // Feed 0.5 s of loud audio.
        for _ in 0..25 { let _ = tx.send(vec![0.2f32; 320]); }
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        core.stop_talk();
        task.await.unwrap();
        // Either an early commit or the final transcription submitted exactly one task with the request text.
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(1500);
        let mut found = None;
        while tokio::time::Instant::now() < deadline && found.is_none() {
            if let Some(t) = store.list_tasks(None).into_iter().find(|t| t.prompt == "往下滚一屏") { found = Some(t); break; }
            let _ = tokio::time::timeout(std::time::Duration::from_millis(50), rx_ev.recv()).await;
        }
        let task_rec = found.expect("task with prompt 往下滚一屏 should be created");
        assert_eq!(task_rec.source, "voice");
        let mut partial_seen = false;
        while let Ok(ev) = rx_ev.try_recv() {
            if let CoreEvent::Transcript { partial: true, text, source, .. } = ev { if source == "voice" && text.contains("小落") { partial_seen = true; } }
        }
        assert!(partial_seen, "expected a partial transcript event");
        // Not submitted twice.
        let _ = wait_for(&mut rx_ev, |e| matches!(e, CoreEvent::TaskFinished { .. }), 1500).await;
        assert_eq!(store.list_tasks(None).iter().filter(|t| t.prompt == "往下滚一屏").count(), 1);
    }

    struct BlockingStt { started: Arc<tokio::sync::Notify>, release: Arc<tokio::sync::Notify> }
    impl SttEngine for BlockingStt {
        fn id(&self) -> &'static str { "blocking" }
        fn label(&self) -> String { "阻塞转写".into() }
        fn transcribe<'a>(&'a self, _wav: &'a [u8], _rate: u32, _lang: &'a str, _hot: &'a [String]) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send + 'a>> {
            Box::pin(async move {
                self.started.notify_one();
                self.release.notified().await;
                Ok("小落，往下滚一屏".to_string())
            })
        }
    }

    #[tokio::test]
    async fn stale_talk_session_does_not_clear_newer_handle_or_submit() {
        let (core, _p, store, _d) = test_core_with(Mode::DryRun, ScriptedBackend::new(vec![]), |c| { c.talk_style = TalkStyle::Hold; });
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Vec<f32>>();
        let handle = TalkHandle { id: 101, finish: CancellationToken::new(), cancel: CancellationToken::new(), stop_audio: Arc::new(|| {}), style: TalkStyle::Hold };
        *core.talk.lock().unwrap() = Some(handle.clone());
        let stt = Arc::new(BlockingStt { started: Arc::new(tokio::sync::Notify::new()), release: Arc::new(tokio::sync::Notify::new()) });
        let stt_dyn: Arc<dyn SttEngine> = stt.clone();
        let c2 = core.clone();
        let task = tokio::spawn(async move { run_talk_session(c2, stt_dyn, SttConfig::default(), TalkStyle::Hold, rx, handle, TalkTimings { partial_interval_ms: 0, partial_min_audio_ms: 0 }).await; });
        for _ in 0..10 { let _ = tx.send(vec![0.2f32; 320]); }
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        core.stop_talk();
        stt.started.notified().await;
        // A new dictation session replaces the old handle before the old final transcription returns.
        *core.talk.lock().unwrap() = Some(TalkHandle { id: 202, finish: CancellationToken::new(), cancel: CancellationToken::new(), stop_audio: Arc::new(|| {}), style: TalkStyle::Hold });
        stt.release.notify_one();
        task.await.unwrap();
        assert_eq!(core.talk.lock().unwrap().as_ref().map(|h| h.id), Some(202));
        assert!(store.list_tasks(None).is_empty(), "stale session must not submit a task");
    }

    #[tokio::test]
    async fn run_talk_session_silence_skips_stt_and_submits_nothing() {
        let (core, _p, store, _d) = test_core_with(Mode::DryRun, ScriptedBackend::new(vec![]), |c| { c.talk_style = TalkStyle::Hold; });
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Vec<f32>>();
        let handle = TalkHandle { id: NEXT_TALK_ID.fetch_add(1, Ordering::SeqCst), finish: CancellationToken::new(), cancel: CancellationToken::new(), stop_audio: Arc::new(|| {}), style: TalkStyle::Hold };
        *core.talk.lock().unwrap() = Some(handle.clone());
        let stt = Arc::new(FakeStt { calls: AtomicUsize::new(0) });
        let stt_dyn: Arc<dyn SttEngine> = stt.clone();
        let c2 = core.clone();
        let timings = TalkTimings { partial_interval_ms: 0, partial_min_audio_ms: 0 };
        let task = tokio::spawn(async move { run_talk_session(c2, stt_dyn, SttConfig::default(), TalkStyle::Hold, rx, handle, timings).await; });
        // ~1.2 s of near-silence: long enough for partials and the final pass, but below the speech threshold.
        for _ in 0..60 { let _ = tx.send(vec![0.001f32; 320]); }
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        core.stop_talk();
        task.await.unwrap();
        assert_eq!(stt.calls.load(std::sync::atomic::Ordering::SeqCst), 0, "silence must not be sent to the transcriber (Whisper echoes the hotword prompt and invents a task)");
        assert!(store.list_tasks(None).is_empty(), "silence must not submit a task");
    }
}
