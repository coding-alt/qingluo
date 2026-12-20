//! Local live conversation mode: VAD segmentation -> configured ASR ->
//! the normal planner/executor pipeline -> configured TTS, repeated until stopped.

use crate::config::{LiveConfig, SttConfig, TtsEngine as TtsEngineKind};
use crate::core::CoreInner;
use crate::types::*;
use crate::voice::audio::{self, Vad, VadEvent, TARGET_RATE};
use crate::voice::stt::SttEngine;
use crate::voice::{self, normalize_transcript};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_util::sync::CancellationToken;

static NEXT_LIVE_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub struct LiveHandle {
    pub id: u64,
    pub cancel: CancellationToken,
    pub stop_audio: Arc<dyn Fn() + Send + Sync>,
}

pub const STOP_PHRASES: &[&str] = &["停止", "停止实时", "停止对话", "结束", "结束实时", "结束对话", "退出", "退出实时", "退出对话", "关闭实时"];

pub fn is_stop_phrase(text: &str) -> bool {
    let mut t = normalize_transcript(text);
    if t.is_empty() { return false; }
    for w in ["你好小落", "小落", "轻落", "你好"] {
        if let Some(rest) = t.strip_prefix(w) {
            t = normalize_transcript(rest);
            break;
        }
    }
    STOP_PHRASES.contains(&t.as_str())
}

pub enum SegmentEvent {
    SpeechStart,
    Utterance(Vec<f32>),
}

const PREROLL_SAMPLES: usize = TARGET_RATE as usize / 2;
const MAX_UTTERANCE_SAMPLES: usize = TARGET_RATE as usize * 30;

pub struct LiveSegmenter {
    vad: Vad,
    samples: Vec<f32>,
    preroll: VecDeque<f32>,
    speech_seen: bool,
}

impl LiveSegmenter {
    pub fn new(silence_ms: u32) -> Self {
        Self { vad: Vad::new(0.018, silence_ms), samples: Vec::new(), preroll: VecDeque::new(), speech_seen: false }
    }

    pub fn reset(&mut self) {
        self.vad.reset();
        self.samples.clear();
        self.preroll.clear();
        self.speech_seen = false;
    }

    fn push_preroll(&mut self, chunk: &[f32]) {
        self.preroll.extend(chunk.iter().copied());
        while self.preroll.len() > PREROLL_SAMPLES {
            self.preroll.pop_front();
        }
    }

    fn take_utterance(&mut self) -> Vec<f32> {
        let s = std::mem::take(&mut self.samples);
        self.reset();
        s
    }

    pub fn push(&mut self, chunk: &[f32]) -> Option<SegmentEvent> {
        if chunk.is_empty() { return None; }
        match self.vad.push(chunk) {
            VadEvent::SpeechStart => {
                self.speech_seen = true;
                self.samples.clear();
                self.samples.extend(self.preroll.drain(..));
                self.samples.extend_from_slice(chunk);
                if self.samples.len() >= MAX_UTTERANCE_SAMPLES {
                    return Some(SegmentEvent::Utterance(self.take_utterance()));
                }
                Some(SegmentEvent::SpeechStart)
            }
            VadEvent::Speech => {
                if self.speech_seen {
                    self.samples.extend_from_slice(chunk);
                    if self.samples.len() >= MAX_UTTERANCE_SAMPLES {
                        return Some(SegmentEvent::Utterance(self.take_utterance()));
                    }
                } else {
                    self.push_preroll(chunk);
                }
                None
            }
            VadEvent::SpeechEnd => {
                if self.speech_seen {
                    Some(SegmentEvent::Utterance(self.take_utterance()))
                } else {
                    self.push_preroll(chunk);
                    None
                }
            }
            VadEvent::Silence => {
                if !self.speech_seen { self.push_preroll(chunk); }
                None
            }
        }
    }
}

fn drain_rx(rx: &mut UnboundedReceiver<Vec<f32>>) {
    while rx.try_recv().is_ok() {}
}

fn set_listening(core: &Arc<CoreInner>) {
    core.emit(CoreEvent::LiveState { state: "listening".into(), detail: None });
}

pub async fn run_live_loop(
    core: Arc<CoreInner>,
    stt: Arc<dyn SttEngine>,
    stt_cfg: SttConfig,
    live_cfg: LiveConfig,
    mut rx: UnboundedReceiver<Vec<f32>>,
    cancel: CancellationToken,
) -> Result<(), String> {
    let mut seg = LiveSegmenter::new(live_cfg.silence_ms);
    set_listening(&core);
    loop {
        let chunk = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Ok(()),
            c = rx.recv() => c,
        };
        let Some(chunk) = chunk else {
            return Err("麦克风已停止，实时对话结束。".into());
        };
        let Some(SegmentEvent::Utterance(samples)) = seg.push(&chunk) else { continue };
        if cancel.is_cancelled() { return Ok(()); }

        let wav = voice::encode_wav(&samples, TARGET_RATE);
        let res = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Ok(()),
            r = stt.transcribe(&wav, TARGET_RATE, &stt_cfg.language, &stt_cfg.hotwords) => r,
        };
        let text = match res {
            Ok(t) => normalize_transcript(&t),
            Err(e) => {
                if stt.is_fatal_error(&e) { return Err(e); }
                core.emit(CoreEvent::Notice { level: "warn".into(), message: format!("实时转写失败：{e}") });
                drain_rx(&mut rx);
                seg.reset();
                set_listening(&core);
                continue;
            }
        };
        if text.is_empty() {
            drain_rx(&mut rx);
            seg.reset();
            set_listening(&core);
            continue;
        }
        core.emit(CoreEvent::LiveState { state: "transcript".into(), detail: Some(text.clone()) });
        if is_stop_phrase(&text) { return Ok(()); }

        if core.is_task_active() {
            core.stop_task();
            tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        }
        let mut events = core.subscribe();
        let task = match core.submit_task(&text, "live") {
            Ok(t) => t,
            Err(e) => {
                core.emit(CoreEvent::Notice { level: "error".into(), message: e });
                drain_rx(&mut rx);
                seg.reset();
                set_listening(&core);
                continue;
            }
        };
        core.emit(CoreEvent::LiveState { state: "thinking".into(), detail: None });
        let mut spoke = false;
        loop {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => { core.stop_task(); return Ok(()); }
                _ = rx.recv() => {}
                ev = events.recv() => match ev {
                    Ok(CoreEvent::Speak { text }) => {
                        if !text.trim().is_empty() { spoke = true; }
                    }
                    Ok(CoreEvent::ConfirmRequest { request }) if request.task_id == task.id => {
                        core.emit(CoreEvent::LiveState { state: "tool".into(), detail: Some("等待屏幕确认…".into()) });
                    }
                    Ok(CoreEvent::TaskFinished { task_id, summary, .. }) if task_id == task.id => {
                        if !spoke && !summary.trim().is_empty() && core.config().tts.engine != TtsEngineKind::Off {
                            if let Some(f) = core.hooks.lock().unwrap().speak.clone() { f(&summary); }
                        }
                        break;
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
        }

        let tts_on = core.config().tts.engine != TtsEngineKind::Off;
        if tts_on {
            core.emit(CoreEvent::LiveState { state: "speaking".into(), detail: None });
            let hook = core.hooks.lock().unwrap().is_speaking.clone();
            if let Some(is_speaking) = hook {
                let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(180);
                while is_speaking() && tokio::time::Instant::now() < deadline {
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => return Ok(()),
                        _ = rx.recv() => {}
                        _ = tokio::time::sleep(std::time::Duration::from_millis(100)) => {}
                    }
                }
            }
        }
        drain_rx(&mut rx);
        seg.reset();
        set_listening(&core);
    }
}

fn fail_live(core: &Arc<CoreInner>, msg: &str) {
    if msg.is_empty() { return; }
    core.emit(CoreEvent::LiveState { state: "error".into(), detail: Some(msg.to_string()) });
    core.emit(CoreEvent::Notice { level: "error".into(), message: format!("实时对话已结束：{msg}") });
}

fn finish_live(core: &Arc<CoreInner>, id: u64) {
    let mine = core.live.lock().unwrap().as_ref().map(|h| h.id == id).unwrap_or(false);
    if !mine {
        return;
    }
    *core.live.lock().unwrap() = None;
    core.hooks.lock().unwrap().live_active = false;
    core.emit(CoreEvent::LiveState { state: "idle".into(), detail: None });
    if matches!(core.companion_state(), CompanionState::Working | CompanionState::Thinking | CompanionState::Listening) && !core.is_task_active() {
        core.set_companion(CompanionState::Idle);
    }
}

impl CoreInner {
    pub fn start_live(self: &Arc<Self>) -> Result<(), String> {
        if self.hooks.lock().unwrap().live_active {
            return Err("实时对话已经在运行。".into());
        }
        let cfg = self.config();
        if cfg.disclosure_accepted_at.is_none() {
            return Err("首次使用实时对话前，请先阅读并同意数据披露说明。".into());
        }
        let stt = voice::build_stt(self, &cfg)?;
        if let Some(f) = self.hooks.lock().unwrap().stop_speaking.clone() { f(); }
        self.discard_talk();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Vec<f32>>();
        let slot: Arc<std::sync::Mutex<Option<audio::RecorderHandle>>> = Arc::new(std::sync::Mutex::new(None));
        let slot_stop = slot.clone();
        let cancel = CancellationToken::new();
        let id = NEXT_LIVE_ID.fetch_add(1, Ordering::SeqCst);
        let handle = LiveHandle {
            id,
            cancel: cancel.clone(),
            stop_audio: Arc::new(move || {
                if let Some(r) = slot_stop.lock().unwrap().take() { r.stop(); }
            }),
        };
        *self.live.lock().unwrap() = Some(handle);
        self.hooks.lock().unwrap().live_active = true;
        self.emit(CoreEvent::LiveState { state: "connecting".into(), detail: None });
        let core = self.clone();
        let stt_cfg = cfg.stt.clone();
        let live_cfg = cfg.live.clone();
        tokio::spawn(async move {
            let pre_stt = stt.clone();
            let pre = tokio::task::spawn_blocking(move || pre_stt.preflight()).await;
            match pre {
                Ok(Ok(())) => {}
                Ok(Err(e)) => { fail_live(&core, &e); finish_live(&core, id); return; }
                Err(e) => { fail_live(&core, &format!("语音识别准备失败：{e}")); finish_live(&core, id); return; }
            }
            if cancel.is_cancelled() { finish_live(&core, id); return; }
            match audio::AudioInput::start(Box::new(move |chunk| { let _ = tx.send(chunk.to_vec()); })) {
                Ok(recorder) => { *slot.lock().unwrap() = Some(recorder); }
                Err(e) => { fail_live(&core, &e); finish_live(&core, id); return; }
            }
            if cancel.is_cancelled() { finish_live(&core, id); return; }
            set_listening(&core);
            match run_live_loop(core.clone(), stt, stt_cfg, live_cfg, rx, cancel.clone()).await {
                Ok(()) => {}
                Err(e) => fail_live(&core, &e),
            }
            finish_live(&core, id);
        });
        Ok(())
    }

    pub fn stop_live(&self) {
        let handle = self.live.lock().unwrap().take();
        let was_active = self.hooks.lock().unwrap().live_active;
        if let Some(h) = handle {
            h.cancel.cancel();
            (h.stop_audio)();
        }
        if was_active {
            if let Some(f) = self.hooks.lock().unwrap().stop_speaking.clone() { f(); }
            if self.is_task_active() { self.stop_task(); }
            self.hooks.lock().unwrap().live_active = false;
            self.emit(CoreEvent::LiveState { state: "idle".into(), detail: None });
        }
    }

    pub fn is_live_active(&self) -> bool { self.hooks.lock().unwrap().live_active }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{PrivacyMode, SttConfig, TtsEngine as TtsEngineKind};
    use crate::core::test_support::*;
    use crate::core::CoreHooks;
    use crate::types::{CoreEvent, Mode};
    use crate::voice::stt::SttEngine;
    use std::collections::VecDeque;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;
    use std::time::Duration;
    use tokio::sync::mpsc;

    struct FakeStt { replies: Mutex<VecDeque<Result<String, String>>> }

    impl FakeStt {
        fn new(items: Vec<Result<String, String>>) -> Self {
            Self { replies: Mutex::new(items.into_iter().collect()) }
        }
    }

    impl SttEngine for FakeStt {
        fn id(&self) -> &'static str { "fake" }
        fn label(&self) -> String { "假转写".into() }
        fn is_fatal_error(&self, msg: &str) -> bool { msg.contains("授权") }
        fn transcribe<'a>(&'a self, _wav: &'a [u8], _sr: u32, _lang: &'a str, _hot: &'a [String]) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
            let r = self.replies.lock().unwrap().pop_front().unwrap_or_else(|| Ok(String::new()));
            Box::pin(async move { r })
        }
    }

    async fn feed_utterance(tx: &mpsc::UnboundedSender<Vec<f32>>) {
        for _ in 0..10 { let _ = tx.send(vec![0.2f32; 320]); }
        tokio::time::sleep(Duration::from_millis(10)).await;
        for _ in 0..20 { let _ = tx.send(vec![0.0f32; 320]); }
    }

    #[test]
    fn segmenter_emits_speech_start_and_utterance_after_silence() {
        let mut seg = LiveSegmenter::new(800);
        let loud = vec![0.2f32; 320];
        let quiet = vec![0.0f32; 320];
        let mut started = false;
        for _ in 0..10 {
            if let Some(SegmentEvent::SpeechStart) = seg.push(&loud) { started = true; }
        }
        assert!(started, "expected SpeechStart");
        let mut utterance = None;
        for _ in 0..45 {
            if let Some(SegmentEvent::Utterance(s)) = seg.push(&quiet) { utterance = Some(s); break; }
        }
        let samples = utterance.expect("expected Utterance after 800ms silence");
        assert!(samples.len() > 0);
        assert!(matches!(seg.push(&quiet), None));
    }

    #[test]
    fn segmenter_ignores_short_clicks_and_caps_long_utterance() {
        let mut seg = LiveSegmenter::new(800);
        let loud = vec![0.2f32; 320];
        let quiet = vec![0.0f32; 320];
        assert!(seg.push(&loud).is_none());
        assert!(seg.push(&quiet).is_none());
        let mut seg = LiveSegmenter::new(800);
        let mut got = None;
        for _ in 0..2000 {
            if let Some(SegmentEvent::Utterance(s)) = seg.push(&loud) { got = Some(s); break; }
        }
        assert!(got.is_some(), "long speech must be force-split");
    }

    #[test]
    fn stop_phrases_are_recognized() {
        for s in ["停止", "小落，结束实时。", "退出实时", "停止对话", "你好小落 停止"] {
            assert!(is_stop_phrase(s), "{s} should be a stop phrase");
        }
        for s in ["停止播放音乐", "打开微信", "继续"] {
            assert!(!is_stop_phrase(s), "{s} should not be a stop phrase");
        }
    }

    #[tokio::test]
    async fn live_loop_submits_tasks_and_ends_on_stop_phrase() {
        let backend = ScriptedBackend::new(vec![vec!["done \"好的\"".into()], vec!["done \"第二句\"".into()]]);
        let (core, _p, store, _d) = test_core_with(Mode::DryRun, backend, |c| { c.tts.engine = TtsEngineKind::Off; c.disclosure_accepted_at = Some(1); });
        let stt: Arc<dyn SttEngine> = Arc::new(FakeStt::new(vec![Ok("任务甲".into()), Ok("任务乙".into()), Ok("停止".into())]));
        let (tx, rx) = mpsc::unbounded_channel::<Vec<f32>>();
        let cancel = CancellationToken::new();
        let mut ev = core.subscribe();
        let c2 = core.clone();
        let task = tokio::spawn(async move { run_live_loop(c2, stt, SttConfig::default(), LiveConfig { silence_ms: 200, ..Default::default() }, rx, cancel).await });
        feed_utterance(&tx).await;
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::TaskFinished { summary, .. } if summary == "好的"), 3000).await.is_some());
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::LiveState { state, .. } if state == "listening"), 2000).await.is_some());
        feed_utterance(&tx).await;
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::TaskFinished { summary, .. } if summary == "第二句"), 3000).await.is_some());
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::LiveState { state, .. } if state == "listening"), 2000).await.is_some());
        feed_utterance(&tx).await;
        let res = tokio::time::timeout(Duration::from_secs(3), task).await.expect("loop should end").unwrap();
        assert!(res.is_ok(), "{res:?}");
        let prompts: Vec<String> = store.list_tasks(None).into_iter().map(|t| t.prompt).collect();
        assert_eq!(prompts.iter().filter(|p| *p == "任务甲").count(), 1);
        assert_eq!(prompts.iter().filter(|p| *p == "任务乙").count(), 1);
    }

    #[tokio::test]
    async fn live_loop_transient_stt_error_keeps_listening_and_fatal_ends() {
        let (core, _p, _store, _d) = test_core_with(Mode::DryRun, ScriptedBackend::new(vec![]), |c| { c.tts.engine = TtsEngineKind::Off; });
        let stt: Arc<dyn SttEngine> = Arc::new(FakeStt::new(vec![Err("网络超时".into()), Err("语音识别授权被拒绝".into())]));
        let (tx, rx) = mpsc::unbounded_channel::<Vec<f32>>();
        let cancel = CancellationToken::new();
        let mut ev = core.subscribe();
        let c2 = core.clone();
        let task = tokio::spawn(async move { run_live_loop(c2, stt, SttConfig::default(), LiveConfig { silence_ms: 200, ..Default::default() }, rx, cancel).await });
        feed_utterance(&tx).await;
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::Notice { level, .. } if level == "warn"), 3000).await.is_some());
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::LiveState { state, .. } if state == "listening"), 2000).await.is_some());
        feed_utterance(&tx).await;
        let res = tokio::time::timeout(Duration::from_secs(3), task).await.expect("loop should end on fatal error").unwrap();
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("授权"));
    }

    #[tokio::test]
    async fn live_loop_submit_failure_keeps_listening() {
        let (core, _p, _store, _d) = test_core_with(Mode::DryRun, ScriptedBackend::new(vec![]), |c| {
            c.tts.engine = TtsEngineKind::Off;
            c.privacy_mode = PrivacyMode::Private;
            c.private_app = Some("不存在的应用".into());
        });
        let stt: Arc<dyn SttEngine> = Arc::new(FakeStt::new(vec![Ok("打开微信".into()), Ok("停止".into())]));
        let (tx, rx) = mpsc::unbounded_channel::<Vec<f32>>();
        let cancel = CancellationToken::new();
        let mut ev = core.subscribe();
        let c2 = core.clone();
        let task = tokio::spawn(async move { run_live_loop(c2, stt, SttConfig::default(), LiveConfig { silence_ms: 200, ..Default::default() }, rx, cancel).await });
        feed_utterance(&tx).await;
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::Notice { level, .. } if level == "error"), 3000).await.is_some());
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::LiveState { state, .. } if state == "listening"), 2000).await.is_some());
        feed_utterance(&tx).await;
        let res = tokio::time::timeout(Duration::from_secs(3), task).await.expect("loop should end").unwrap();
        assert!(res.is_ok(), "{res:?}");
    }

    #[tokio::test]
    async fn live_loop_waits_for_speaking_hook() {
        let backend = ScriptedBackend::new(vec![vec!["done \"你好\"".into()]]);
        let (core, _p, _store, _d) = test_core_with(Mode::DryRun, backend, |c| { c.tts.engine = TtsEngineKind::Edge; });
        let speaking = Arc::new(AtomicBool::new(false));
        let spoken: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
        {
            let sp = speaking.clone();
            let log = spoken.clone();
            let sp2 = speaking.clone();
            core.set_hooks(CoreHooks {
                speak: Some(Arc::new(move |t: &str| { log.lock().unwrap().push(t.to_string()); sp.store(true, Ordering::SeqCst); })),
                is_speaking: Some(Arc::new(move || sp2.load(Ordering::SeqCst))),
                ..Default::default()
            });
        }
        let stt: Arc<dyn SttEngine> = Arc::new(FakeStt::new(vec![Ok("你好".into()), Ok("停止".into())]));
        let (tx, rx) = mpsc::unbounded_channel::<Vec<f32>>();
        let cancel = CancellationToken::new();
        let mut ev = core.subscribe();
        let c2 = core.clone();
        let task = tokio::spawn(async move { run_live_loop(c2, stt, SttConfig::default(), LiveConfig { silence_ms: 200, ..Default::default() }, rx, cancel).await });
        feed_utterance(&tx).await;
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::LiveState { state, .. } if state == "speaking"), 3000).await.is_some());
        assert!(speaking.load(Ordering::SeqCst));
        assert_eq!(spoken.lock().unwrap().as_slice(), &["你好".to_string()]);
        speaking.store(false, Ordering::SeqCst);
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::LiveState { state, .. } if state == "listening"), 3000).await.is_some());
        feed_utterance(&tx).await;
        let res = tokio::time::timeout(Duration::from_secs(3), task).await.expect("loop should end").unwrap();
        assert!(res.is_ok(), "{res:?}");
    }
}
