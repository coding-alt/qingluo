//! Full-duplex local live conversation mode.
//!
//! The microphone stays active for the whole session (hardware echo cancellation on macOS):
//! speech is segmented with an adaptive endpoint, Apple Speech streams partial transcripts
//! while the user is still talking, and the response pipeline (planner/executor + TTS) runs
//! concurrently. Speaking over the assistant barges in immediately, and speech during the
//! thinking/speaking phases is never discarded.

use crate::config::{LiveConfig, SttConfig, TtsEngine as TtsEngineKind};
use crate::core::CoreInner;
use crate::types::*;
use crate::voice::audio::{self, TARGET_RATE};
use crate::voice::stt::{LiveSttStream, SttEngine};
use crate::voice::{self, normalize_transcript};
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::broadcast;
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
}

const PREROLL_SAMPLES: usize = TARGET_RATE as usize * 3 / 5; // 600 ms
const MAX_UTTERANCE_SAMPLES: usize = TARGET_RATE as usize * 60;

/// Energy VAD tuned for continuous conversation: adaptive noise floor, 600 ms pre-roll and
/// no built-in endpoint (the live loop decides when a sentence is complete using both silence
/// duration and the streaming partial transcript).
pub struct LiveSegmenter {
    noise_floor: f32,
    base_threshold: f32,
    sample_rate: u32,
    min_speech_ms: u32,
    voiced_ms: u32,
    in_speech: bool,
    silence_ms: u32,
    speech_ms: u32,
    samples: Vec<f32>,
    preroll: VecDeque<f32>,
    echo_guard: bool,
}

impl LiveSegmenter {
    pub fn new(_silence_ms: u32) -> Self {
        Self {
            noise_floor: 0.0035,
            base_threshold: 0.013,
            sample_rate: TARGET_RATE,
            min_speech_ms: 120,
            voiced_ms: 0,
            in_speech: false,
            silence_ms: 0,
            speech_ms: 0,
            samples: Vec::new(),
            preroll: VecDeque::new(),
            echo_guard: false,
        }
    }

    pub fn with_rate(mut self, rate: u32) -> Self {
        self.sample_rate = rate.max(1);
        self
    }

    pub fn set_echo_guard(&mut self, on: bool) {
        if self.echo_guard == on { return; }
        self.echo_guard = on;
        if !self.in_speech { self.voiced_ms = 0; }
    }

    pub fn reset(&mut self) {
        self.voiced_ms = 0;
        self.in_speech = false;
        self.silence_ms = 0;
        self.speech_ms = 0;
        self.samples.clear();
        self.preroll.clear();
    }

    pub fn in_speech(&self) -> bool { self.in_speech }
    pub fn silence_ms(&self) -> u32 { self.silence_ms }
    pub fn speech_ms(&self) -> u32 { self.speech_ms }
    pub fn samples(&self) -> &[f32] { &self.samples }

    pub fn take_utterance(&mut self) -> Vec<f32> {
        let out = std::mem::take(&mut self.samples);
        self.reset();
        out
    }

    fn threshold(&self) -> f32 {
        let base = if self.echo_guard { self.base_threshold.max(0.030) } else { self.base_threshold };
        base.max(self.noise_floor * 2.5).min(0.08)
    }

    fn push_preroll(&mut self, chunk: &[f32]) {
        self.preroll.extend(chunk.iter().copied());
        while self.preroll.len() > PREROLL_SAMPLES {
            self.preroll.pop_front();
        }
    }

    pub fn push(&mut self, chunk: &[f32]) -> Option<SegmentEvent> {
        if chunk.is_empty() { return None; }
        let rms = audio::Vad::rms(chunk);
        let chunk_ms = (chunk.len() as u64 * 1000 / self.sample_rate as u64).max(1) as u32;
        let voiced = rms >= self.threshold();
        if self.in_speech {
            self.speech_ms = self.speech_ms.saturating_add(chunk_ms);
            if self.samples.len() < MAX_UTTERANCE_SAMPLES {
                let remain = MAX_UTTERANCE_SAMPLES - self.samples.len();
                let take = chunk.len().min(remain);
                self.samples.extend_from_slice(&chunk[..take]);
            }
            if voiced {
                self.silence_ms = 0;
            } else {
                self.silence_ms = self.silence_ms.saturating_add(chunk_ms);
            }
            return None;
        }
        self.push_preroll(chunk);
        if voiced {
            self.voiced_ms = self.voiced_ms.saturating_add(chunk_ms);
            let min_ms = if self.echo_guard { 180 } else { self.min_speech_ms };
            if self.voiced_ms >= min_ms {
                self.in_speech = true;
                self.voiced_ms = 0;
                self.silence_ms = 0;
                self.speech_ms = chunk_ms;
                self.samples.clear();
                self.samples.extend(self.preroll.drain(..));
                return Some(SegmentEvent::SpeechStart);
            }
        } else {
            self.voiced_ms = 0;
            // Slowly adapt the noise floor from non-speech audio.
            let sample = rms.min(0.05);
            self.noise_floor = (self.noise_floor * 0.975 + sample * 0.025).clamp(0.001, 0.035);
        }
        None
    }
}

fn live_base_silence(ms: u32) -> u32 {
    if ms < 900 { 1200 } else { ms.min(2500) }
}

fn ends_with_sentence_punct(text: &str) -> bool {
    let t = text.trim_end();
    matches!(t.chars().last(), Some('。' | '！' | '!' | '？' | '?' | '…' | '.'))
}

fn ends_with_incomplete(text: &str) -> bool {
    let t = text.trim_end();
    if t.is_empty() { return true; }
    let last = t.chars().last().unwrap_or(' ');
    if matches!(last, '，' | ',' | '、' | '；' | ';' | '：' | ':') {
        return true;
    }
    const TRAILING: &[&str] = &[
        "然后", "还有", "而且", "但是", "不过", "因为", "所以", "就是", "接着", "并且",
        "或者", "那个", "这个", "另外", "比如", "嗯", "呃", "额", "再", "先",
    ];
    TRAILING.iter().any(|w| t.ends_with(w))
}

fn required_silence_ms(base: u32, partial: &str) -> u32 {
    let b = base.clamp(700, 2500);
    let p = partial.trim();
    if p.is_empty() {
        return (b + 250).min(2600);
    }
    if ends_with_sentence_punct(p) {
        return b.saturating_sub(350).max(650);
    }
    let last = p.chars().last().unwrap_or(' ');
    if matches!(last, '，' | ',' | '、' | '；' | ';' | '：' | ':') {
        return (b + 700).min(2600);
    }
    if ends_with_incomplete(p) {
        return (b + 800).min(2800);
    }
    b
}

fn join_prompts(prev: &str, next: &str) -> String {
    let a = prev.trim();
    let b = next.trim();
    if a.is_empty() { return b.to_string(); }
    if b.is_empty() { return a.to_string(); }
    let ends_punct = matches!(a.chars().last(), Some('，' | ',' | '。' | '！' | '？' | '!' | '?' | '；' | ';'));
    if ends_punct || b.starts_with('，') || b.starts_with(',') {
        format!("{a}{b}")
    } else {
        format!("{a}，{b}")
    }
}

fn task_has_side_effects(core: &CoreInner, task_id: &str) -> bool {
    let Some(task) = core.store().get_task(task_id) else { return true; };
    task.steps.iter().any(|s| matches!(s.kind, StepKind::Command | StepKind::Confirm))
}

enum LiveMsg {
    Finalized {
        seq: u64,
        result: Result<String, String>,
        ended_at: Instant,
    },
}

struct ActiveSpeech {
    seq: u64,
    stream: Option<Box<dyn LiveSttStream>>,
    partial: String,
    started_at: Instant,
}

struct Response {
    task_id: String,
    task_finished: bool,
    spoke: bool,
}

#[derive(Clone)]
struct LastCommit {
    prompt: String,
    at: Instant,
    soft: bool,
    task_id: String,
}

struct LiveRun {
    core: Arc<CoreInner>,
    stt: Arc<dyn SttEngine>,
    stt_cfg: SttConfig,
    base_silence: u32,
    echo_cancelled: bool,
    cancel: CancellationToken,
    msg_tx: tokio::sync::mpsc::UnboundedSender<LiveMsg>,
    msg_rx: tokio::sync::mpsc::UnboundedReceiver<LiveMsg>,
    events: broadcast::Receiver<CoreEvent>,
    seg: LiveSegmenter,
    active: Option<ActiveSpeech>,
    resp: Option<Response>,
    last_commit: Option<LastCommit>,
    held_turn: Option<String>,
    held_at: Option<Instant>,
    barge_muted: bool,
    confirming: bool,
    last_state: (String, Option<String>),
    next_seq: u64,
    next_final_seq: u64,
    pending_finalized: BTreeMap<u64, (Result<String, String>, Instant)>,
    live_id: Option<u64>,
    is_speaking_hook: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    stop_speaking_hook: Option<Arc<dyn Fn() + Send + Sync>>,
    speak_hook: Option<Arc<dyn Fn(&str) + Send + Sync>>,
    tts_on: bool,
    was_tts_speaking: bool,
}

impl LiveRun {
    fn tts_speaking(&self) -> bool {
        self.is_speaking_hook.as_ref().map(|f| f()).unwrap_or(false)
    }

    fn set_state(&mut self, state: &str, detail: Option<String>) {
        let next = (state.to_string(), detail.clone());
        if self.last_state == next { return; }
        self.last_state = next;
        self.core.emit(CoreEvent::LiveState { state: state.to_string(), detail });
    }

    fn listening_detail(&self) -> Option<String> {
        self.active.as_ref().map(|a| a.partial.clone()).filter(|p| !p.trim().is_empty())
    }

    fn refresh_state(&mut self) {
        if self.confirming && self.resp.is_some() {
            self.set_state("tool", Some("等待屏幕确认…".into()));
            return;
        }
        if self.resp.is_some() {
            if self.tts_speaking() {
                self.set_state("speaking", None);
            } else {
                self.set_state("thinking", None);
            }
            return;
        }
        let detail = self.listening_detail();
        self.set_state("listening", detail);
    }

    fn stop_output(&mut self) {
        if self.core.is_task_active() {
            self.core.stop_task();
        }
        if let Some(f) = self.stop_speaking_hook.clone() {
            f();
        }
    }

    fn complete_response(&mut self) {
        self.resp = None;
        self.confirming = false;
        self.barge_muted = false;
        self.refresh_state();
    }

    async fn submit_prompt(&mut self, prompt: String, soft: bool) {
        let prompt = prompt.trim().to_string();
        if prompt.is_empty() {
            self.refresh_state();
            return;
        }
        let had_response = self.resp.is_some() || self.core.is_task_active() || self.tts_speaking();
        if had_response {
            self.stop_output();
            self.resp = None;
            self.confirming = false;
            self.barge_muted = true;
            let deadline = Instant::now() + Duration::from_millis(500);
            while self.core.is_task_active() && Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        self.set_state("transcript", Some(prompt.clone()));
        let now = Instant::now();
        match self.core.submit_task(&prompt, "live") {
            Ok(task) => {
                self.resp = Some(Response { task_id: task.id.clone(), task_finished: false, spoke: false });
                self.barge_muted = false;
                self.confirming = false;
                self.last_commit = Some(LastCommit { prompt, at: now, soft, task_id: task.id });
                self.set_state("thinking", None);
            }
            Err(e) => {
                self.core.emit(CoreEvent::Notice { level: "error".into(), message: e });
                self.resp = None;
                self.confirming = false;
                self.barge_muted = false;
                self.refresh_state();
            }
        }
    }

    fn handle_speech_start(&mut self) {
        let seq = self.next_seq;
        self.next_seq += 1;
        let stream = self.stt.start_live_stream(&self.stt_cfg.language, &self.stt_cfg.hotwords);
        if let Some(s) = &stream {
            s.append(self.seg.samples());
        }
        self.active = Some(ActiveSpeech {
            seq,
            stream,
            partial: String::new(),
            started_at: Instant::now(),
        });
        let speaking = self.tts_speaking();
        if self.resp.is_some() || self.core.is_task_active() || speaking {
            // Barge-in: immediately stop the assistant's speech/task; keep listening.
            // Interrupting an answer already being spoken starts a fresh instruction;
            // interrupting while it is still thinking keeps the continuation merge path.
            let already_spoke = self.resp.as_ref().map(|r| r.spoke).unwrap_or(false);
            if speaking || already_spoke {
                self.last_commit = None;
            }
            self.stop_output();
            self.resp = None;
            self.confirming = false;
            self.barge_muted = true;
        }
        if self.resp.is_none() {
            self.refresh_state();
        }
    }

    fn push_audio(&mut self, chunk: &[f32]) {
        let speaking = self.tts_speaking();
        if !self.echo_cancelled && speaking {
            // Without echo cancellation the microphone would hear the assistant itself;
            // this fallback ignores input while it is speaking.
            return;
        }
        if self.echo_cancelled {
            self.seg.set_echo_guard(speaking);
        }
        let event = self.seg.push(chunk);
        if matches!(event, Some(SegmentEvent::SpeechStart)) {
            self.handle_speech_start();
            return;
        }
        if !self.seg.in_speech() {
            return;
        }
        if let Some(act) = self.active.as_mut() {
            let rotated = act.stream.as_ref().map(|s| s.is_done()).unwrap_or(false);
            if rotated {
                // The recognizer finished its own segment early (silence / task cap) while the
                // VAD still hears speech: start a fresh stream with the full utterance audio.
                act.stream = self.stt.start_live_stream(&self.stt_cfg.language, &self.stt_cfg.hotwords);
                if let Some(ns) = &act.stream {
                    ns.append(self.seg.samples());
                }
                if act.stream.as_ref().map(|s| s.is_done()).unwrap_or(false) {
                    act.stream = None;
                }
            } else if let Some(s) = &act.stream {
                s.append(chunk);
            }
            let partial = act.stream.as_ref().map(|s| s.partial()).unwrap_or_default();
            if partial != act.partial {
                act.partial = partial;
                if self.resp.is_none() && !self.confirming {
                    self.refresh_state();
                }
            }
        }
        let partial = self.active.as_ref().map(|a| a.partial.clone()).unwrap_or_default();
        let required = required_silence_ms(self.base_silence, &partial);
        if self.seg.silence_ms() >= required || self.seg.samples().len() >= MAX_UTTERANCE_SAMPLES {
            self.finalize_utterance();
        }
    }

    fn finalize_utterance(&mut self) {
        let Some(act) = self.active.take() else { return; };
        let samples = self.seg.take_utterance();
        let seq = act.seq;
        let ended_at = Instant::now();
        let stt = self.stt.clone();
        let cfg = self.stt_cfg.clone();
        let cancel = self.cancel.clone();
        let tx = self.msg_tx.clone();
        let fallback_partial = act.partial;
        let mut stream = act.stream;
        tokio::spawn(async move {
            let result: Result<String, String>;
            if let Some(st) = stream.take() {
                let fin = tokio::select! {
                    _ = cancel.cancelled() => return,
                    r = tokio::time::timeout(Duration::from_millis(3200), st.finish()) => r,
                };
                result = match fin {
                    Ok(Ok(t)) if !t.trim().is_empty() => Ok(t),
                    Ok(Ok(_)) | Err(_) if !fallback_partial.trim().is_empty() => Ok(fallback_partial.clone()),
                    Ok(Ok(_)) => Ok(String::new()),
                    Ok(Err(e)) => Err(e),
                    Err(_) => Err("语音识别超时，请重试。".into()),
                };
            } else if samples.is_empty() {
                result = Ok(String::new());
            } else {
                let wav = voice::encode_wav(&samples, TARGET_RATE);
                result = tokio::select! {
                    _ = cancel.cancelled() => return,
                    r = stt.transcribe(&wav, TARGET_RATE, &cfg.language, &cfg.hotwords) => r,
                };
            }
            let mut result = result;
            if let Err(ref e) = result {
                if !samples.is_empty() && !stt.is_fatal_error(e) && stt.id() != "fake-no-retry" {
                    let wav = voice::encode_wav(&samples, TARGET_RATE);
                    let retry = tokio::select! {
                        _ = cancel.cancelled() => return,
                        r = stt.transcribe(&wav, TARGET_RATE, &cfg.language, &cfg.hotwords) => r,
                    };
                    if retry.is_ok() || fallback_partial.trim().is_empty() {
                        result = retry;
                    }
                }
            }
            let _ = tx.send(LiveMsg::Finalized { seq, result, ended_at });
        });
        if self.resp.is_none() {
            self.refresh_state();
        }
    }

    async fn handle_finalized_message(&mut self, seq: u64, result: Result<String, String>, ended_at: Instant) -> Result<bool, String> {
        self.pending_finalized.insert(seq, (result, ended_at));
        loop {
            let Some((result, ended_at)) = self.pending_finalized.remove(&self.next_final_seq) else { break; };
            self.next_final_seq += 1;
            if self.handle_finalized(result, ended_at).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    async fn handle_finalized(&mut self, result: Result<String, String>, ended_at: Instant) -> Result<bool, String> {
        let raw = match result {
            Ok(t) => t,
            Err(e) => {
                if self.stt.is_fatal_error(&e) {
                    return Err(e);
                }
                self.core.emit(CoreEvent::Notice { level: "warn".into(), message: format!("实时转写失败：{e}") });
                self.last_state = (String::new(), None);
                self.refresh_state();
                return Ok(false);
            }
        };
        let norm = normalize_transcript(&raw);
        if norm.is_empty() {
            self.refresh_state();
            return Ok(false);
        }
        if is_stop_phrase(&norm) {
            self.stop_output();
            self.resp = None;
            self.confirming = false;
            return Ok(true);
        }
        let soft = !ends_with_sentence_punct(raw.trim());
        let speaking = self.tts_speaking();
        let response_active = self.resp.is_some() || self.core.is_task_active() || speaking;
        let continued_quickly = self.active.as_ref()
            .and_then(|a| a.started_at.checked_duration_since(ended_at))
            .map(|d| d <= Duration::from_millis(1800))
            .unwrap_or(false);
        if soft && self.active.is_some() && (response_active || continued_quickly) {
            self.held_turn = Some(match self.held_turn.take() {
                Some(prev) => join_prompts(&prev, &norm),
                None => norm,
            });
            self.held_at = Some(Instant::now());
            self.refresh_state();
            return Ok(false);
        }
        let mut prompt = match self.held_turn.take() {
            Some(prev) => join_prompts(&prev, &norm),
            None => norm.clone(),
        };
        self.held_at = None;
        if let Some(last) = self.last_commit.clone() {
            let recent = Instant::now().duration_since(last.at) <= Duration::from_millis(2600);
            let still_active = self.resp.is_some() || self.core.is_task_active() || self.tts_speaking() || self.barge_muted;
            if recent && last.soft && still_active && soft && !task_has_side_effects(&self.core, &last.task_id) {
                prompt = join_prompts(&last.prompt, &prompt);
            }
        }
        self.submit_prompt(prompt, soft).await;
        Ok(false)
    }

    fn handle_event(&mut self, ev: CoreEvent) {
        match ev {
            CoreEvent::Speak { text } => {
                if self.barge_muted || self.resp.is_none() {
                    if let Some(f) = self.stop_speaking_hook.clone() { f(); }
                } else if let Some(resp) = self.resp.as_mut() {
                    if !text.trim().is_empty() { resp.spoke = true; }
                }
            }
            CoreEvent::ConfirmRequest { request } => {
                if self.resp.as_ref().map(|r| r.task_id == request.task_id).unwrap_or(false) {
                    self.confirming = true;
                    self.set_state("tool", Some("等待屏幕确认…".into()));
                }
            }
            CoreEvent::ConfirmResolved { .. } => {
                if self.confirming {
                    self.confirming = false;
                    self.refresh_state();
                }
            }
            CoreEvent::TaskFinished { task_id, summary, .. } => {
                let matches = self.resp.as_ref().map(|r| r.task_id == task_id).unwrap_or(false);
                if !matches { return; }
                if let Some(resp) = self.resp.as_mut() {
                    resp.task_finished = true;
                }
                let needs_summary_speak = self.resp.as_ref().map(|r| !r.spoke).unwrap_or(false)
                    && !summary.trim().is_empty()
                    && self.tts_on;
                if needs_summary_speak {
                    if let Some(f) = self.speak_hook.clone() { f(&summary); }
                    if let Some(resp) = self.resp.as_mut() { resp.spoke = true; }
                }
                if !self.tts_speaking() {
                    self.complete_response();
                } else {
                    self.refresh_state();
                }
            }
            _ => {}
        }
    }

    fn tick(&mut self) {
        let speaking = self.tts_speaking();
        if speaking != self.was_tts_speaking {
            self.was_tts_speaking = speaking;
            if self.echo_cancelled {
                self.seg.set_echo_guard(speaking);
            }
            if speaking && self.resp.is_some() {
                self.confirming = false;
                self.set_state("speaking", None);
            } else if !speaking {
                if self.resp.as_ref().map(|r| r.task_finished).unwrap_or(false) {
                    self.complete_response();
                } else {
                    self.refresh_state();
                }
            }
        }
        if let Some(resp) = self.resp.as_ref() {
            if resp.task_finished && !speaking {
                self.complete_response();
                return;
            }
        }
        if self.resp.is_some() && !self.confirming {
            if speaking {
                self.set_state("speaking", None);
            } else {
                self.set_state("thinking", None);
            }
        }
    }

    fn flush_held_if_due(&self) -> Option<String> {
        let held = self.held_turn.as_ref()?;
        if self.active.is_some() { return None; }
        let due = self.held_at.map(|t| t.elapsed() >= Duration::from_millis(1800)).unwrap_or(true);
        if due { Some(held.clone()) } else { None }
    }
}

async fn run_live_loop_with(
    core: Arc<CoreInner>,
    stt: Arc<dyn SttEngine>,
    stt_cfg: SttConfig,
    live_cfg: LiveConfig,
    mut rx: UnboundedReceiver<Vec<f32>>,
    cancel: CancellationToken,
    echo_cancelled: bool,
    live_id: Option<u64>,
) -> Result<(), String> {
    let (msg_tx, msg_rx) = tokio::sync::mpsc::unbounded_channel();
    let events = core.subscribe();
    let (is_speaking_hook, stop_speaking_hook, speak_hook) = {
        let hooks = core.hooks.lock().unwrap();
        (hooks.is_speaking.clone(), hooks.stop_speaking.clone(), hooks.speak.clone())
    };
    let tts_on = core.config().tts.engine != TtsEngineKind::Off;
    let mut run = LiveRun {
        core: core.clone(),
        stt,
        stt_cfg,
        base_silence: live_base_silence(live_cfg.silence_ms),
        echo_cancelled,
        cancel: cancel.clone(),
        msg_tx,
        msg_rx,
        events,
        seg: LiveSegmenter::new(live_cfg.silence_ms),
        active: None,
        resp: None,
        last_commit: None,
        held_turn: None,
        held_at: None,
        barge_muted: false,
        confirming: false,
        last_state: (String::new(), None),
        next_seq: 1,
        next_final_seq: 1,
        pending_finalized: BTreeMap::new(),
        live_id,
        is_speaking_hook,
        stop_speaking_hook,
        speak_hook,
        tts_on,
        was_tts_speaking: false,
    };
    run.set_state("listening", None);
    let mut tick = tokio::time::interval(Duration::from_millis(40));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                if run.live_id.is_none() { run.stop_output(); }
                return Ok(());
            }
            msg = run.msg_rx.recv() => {
                if let Some(LiveMsg::Finalized { seq, result, ended_at }) = msg {
                    match run.handle_finalized_message(seq, result, ended_at).await {
                        Ok(true) => return Ok(()),
                        Ok(false) => {}
                        Err(e) => {
                            if run.live_id.map(|id| live_is_current(&run.core, id)).unwrap_or(true) {
                                run.stop_output();
                            }
                            return Err(e);
                        }
                    }
                }
            }
            ev = run.events.recv() => match ev {
                Ok(e) => run.handle_event(e),
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => {}
            },
            chunk = rx.recv() => {
                match chunk {
                    Some(chunk) => run.push_audio(&chunk),
                    None => return Err("麦克风已停止，实时对话结束。".into()),
                }
            }
            _ = tick.tick() => {
                run.tick();
                if let Some(prompt) = run.flush_held_if_due() {
                    run.held_turn = None;
                    run.held_at = None;
                    if is_stop_phrase(&prompt) {
                        run.stop_output();
                        return Ok(());
                    }
                    run.submit_prompt(prompt, true).await;
                }
            }
        }
    }
}

pub async fn run_live_loop(
    core: Arc<CoreInner>,
    stt: Arc<dyn SttEngine>,
    stt_cfg: SttConfig,
    live_cfg: LiveConfig,
    rx: UnboundedReceiver<Vec<f32>>,
    cancel: CancellationToken,
) -> Result<(), String> {
    run_live_loop_with(core, stt, stt_cfg, live_cfg, rx, cancel, true, None).await
}

fn fail_live(core: &Arc<CoreInner>, msg: &str) {
    if msg.is_empty() { return; }
    core.emit(CoreEvent::LiveState { state: "error".into(), detail: Some(msg.to_string()) });
    core.emit(CoreEvent::Notice { level: "error".into(), message: format!("实时对话已结束：{msg}") });
}

fn live_is_current(core: &CoreInner, id: u64) -> bool {
    core.live.lock().unwrap().as_ref().map(|h| h.id == id).unwrap_or(false)
}

fn finish_live(core: &Arc<CoreInner>, id: u64) {
    if !live_is_current(core, id) {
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
            let started = audio::AudioInput::start_live(Box::new(move |chunk| { let _ = tx.send(chunk.to_vec()); }));
            let aec_active = match started {
                Ok((recorder, aec)) => {
                    *slot.lock().unwrap() = Some(recorder);
                    aec
                }
                Err(e) => { fail_live(&core, &e); finish_live(&core, id); return; }
            };
            if cancel.is_cancelled() {
                if let Some(r) = slot.lock().unwrap().take() { r.stop(); }
                finish_live(&core, id);
                return;
            }
            let res = run_live_loop_with(core.clone(), stt, stt_cfg, live_cfg, rx, cancel.clone(), aec_active, Some(id)).await;
            if let Some(r) = slot.lock().unwrap().take() { r.stop(); }
            // Only stop speech/task if this live session is still the current one; a restarted
            // session may already own playback and a running task.
            if live_is_current(&core, id) {
                if let Some(f) = core.hooks.lock().unwrap().stop_speaking.clone() { f(); }
                if core.is_task_active() { core.stop_task(); }
            }
            match res {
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
    use crate::voice::stt::{LiveSttStream, SttEngine};
    use std::collections::VecDeque;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;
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

    struct FakeStream {
        shared: Arc<Mutex<FakeStreamState>>,
    }
    struct FakeStreamState {
        partial: String,
        final_text: String,
    }
    impl LiveSttStream for FakeStream {
        fn append(&self, _samples: &[f32]) {}
        fn partial(&self) -> String { self.shared.lock().unwrap().partial.clone() }
        fn finish(self: Box<Self>) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send>> {
            let text = self.shared.lock().unwrap().final_text.clone();
            Box::pin(async move { Ok(text) })
        }
    }
    struct StreamingFakeStt {
        states: Mutex<VecDeque<Arc<Mutex<FakeStreamState>>>>,
        url_calls: Mutex<Vec<Vec<u8>>>,
    }
    impl StreamingFakeStt {
        fn new(items: Vec<&str>) -> Self {
            let states = items.into_iter().map(|t| {
                Arc::new(Mutex::new(FakeStreamState { partial: t.to_string(), final_text: t.to_string() }))
            }).collect();
            Self { states: Mutex::new(states), url_calls: Mutex::new(vec![]) }
        }
    }
    impl SttEngine for StreamingFakeStt {
        fn id(&self) -> &'static str { "fake-stream" }
        fn label(&self) -> String { "假流式".into() }
        fn transcribe<'a>(&'a self, wav: &'a [u8], _sr: u32, _lang: &'a str, _hot: &'a [String]) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
            self.url_calls.lock().unwrap().push(wav.to_vec());
            Box::pin(async move { Ok(String::new()) })
        }
        fn start_live_stream(&self, _language: &str, _hotwords: &[String]) -> Option<Box<dyn LiveSttStream>> {
            let state = self.states.lock().unwrap().pop_front()?;
            Some(Box::new(FakeStream { shared: state }))
        }
    }

    async fn feed_utterance(tx: &mpsc::UnboundedSender<Vec<f32>>) {
        for _ in 0..10 { let _ = tx.send(vec![0.2f32; 320]); }
        tokio::time::sleep(Duration::from_millis(10)).await;
        for _ in 0..100 { let _ = tx.send(vec![0.0f32; 320]); }
    }

    #[test]
    fn segmenter_keeps_sentence_together_across_short_pauses_and_prepares_preroll() {
        let mut seg = LiveSegmenter::new(1400);
        let loud = vec![0.2f32; 320];
        let quiet = vec![0.0f32; 320];
        let mut started = false;
        for _ in 0..10 {
            if let Some(SegmentEvent::SpeechStart) = seg.push(&loud) { started = true; }
        }
        assert!(started, "expected SpeechStart");
        for _ in 0..20 { assert!(seg.push(&quiet).is_none()); }
        assert!(seg.in_speech(), "short pause must not end speech in the segmenter");
        assert!(seg.silence_ms() >= 400);
        for _ in 0..10 { seg.push(&loud); }
        assert_eq!(seg.silence_ms(), 0, "resumed speech resets silence");
        let samples = seg.take_utterance();
        assert!(samples.len() >= 40 * 320);
        assert!(!seg.in_speech());
    }

    #[test]
    fn endpoint_extends_for_commas_and_shortens_for_final_punctuation() {
        let base = 1400;
        assert_eq!(required_silence_ms(base, "打开微信。"), 1050);
        assert_eq!(required_silence_ms(base, "打开微信，"), 2100);
        assert_eq!(required_silence_ms(base, "帮我打开微信然后"), 2200);
        assert_eq!(required_silence_ms(base, "帮我打开微信"), 1400);
        assert!(required_silence_ms(base, "") > base);
        assert_eq!(live_base_silence(400), 1200, "legacy too-short setting is raised");
        assert_eq!(live_base_silence(1400), 1400);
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
    async fn live_loop_waits_for_full_sentence_with_pause_in_middle() {
        let backend = ScriptedBackend::new(vec![vec!["done \"已打开\"".into()]]);
        let (core, _p, store, _d) = test_core_with(Mode::DryRun, backend, |c| { c.tts.engine = TtsEngineKind::Off; });
        let stt: Arc<dyn SttEngine> = Arc::new(StreamingFakeStt::new(vec!["帮我打开微信然后"]));
        let (tx, rx) = mpsc::unbounded_channel::<Vec<f32>>();
        let cancel = CancellationToken::new();
        let mut ev = core.subscribe();
        let c2 = core.clone();
        let cancel2 = cancel.clone();
        let task = tokio::spawn(async move { run_live_loop(c2, stt, SttConfig::default(), LiveConfig { silence_ms: 200, ..Default::default() }, rx, cancel2).await });
        // Speak the first half, pause ~600 ms (well past the old 400 ms cutoff), continue speaking.
        for _ in 0..10 { let _ = tx.send(vec![0.2f32; 320]); }
        for _ in 0..30 { let _ = tx.send(vec![0.0f32; 320]); }
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert!(store.list_tasks(None).is_empty(), "mid-sentence pause must not submit a half sentence");
        for _ in 0..10 { let _ = tx.send(vec![0.2f32; 320]); }
        for _ in 0..100 { let _ = tx.send(vec![0.0f32; 320]); }
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::TaskFinished { .. }), 3000).await.is_some());
        let prompts: Vec<String> = store.list_tasks(None).into_iter().map(|t| t.prompt).collect();
        assert_eq!(prompts, vec!["帮我打开微信然后".to_string()]);
        cancel.cancel();
        let _ = tokio::time::timeout(Duration::from_secs(2), task).await;
    }

    #[tokio::test]
    async fn live_loop_transient_stt_error_keeps_listening_and_fatal_ends() {
        let (core, _p, _store, _d) = test_core_with(Mode::DryRun, ScriptedBackend::new(vec![]), |c| { c.tts.engine = TtsEngineKind::Off; });
        let stt: Arc<dyn SttEngine> = Arc::new(FakeStt::new(vec![Err("网络超时".into()), Err("网络超时".into()), Err("语音识别授权被拒绝".into())]));
        let (tx, rx) = mpsc::unbounded_channel::<Vec<f32>>();
        let cancel = CancellationToken::new();
        let mut ev = core.subscribe();
        let c2 = core.clone();
        let task = tokio::spawn(async move { run_live_loop(c2, stt, SttConfig::default(), LiveConfig { silence_ms: 200, ..Default::default() }, rx, cancel).await });
        feed_utterance(&tx).await;
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::Notice { level, .. } if level == "warn"), 3000).await.is_some());
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::LiveState { state, .. } if state == "listening"), 2000).await.is_some());
        feed_utterance(&tx).await;
        let res = tokio::time::timeout(Duration::from_secs(4), task).await.expect("loop should end on fatal error").unwrap();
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

    #[tokio::test]
    async fn live_loop_barge_in_stops_speaking_and_accepts_new_instruction() {
        let backend = ScriptedBackend::new(vec![vec!["done \"第一段回答\"".into()], vec!["done \"好的\"".into()]]);
        let (core, _p, store, _d) = test_core_with(Mode::DryRun, backend, |c| { c.tts.engine = TtsEngineKind::Edge; });
        let speaking = Arc::new(AtomicBool::new(false));
        let stopped = Arc::new(AtomicBool::new(false));
        let spoken: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
        {
            let sp = speaking.clone();
            let log = spoken.clone();
            let sp2 = speaking.clone();
            let st = stopped.clone();
            let sp3 = speaking.clone();
            core.set_hooks(CoreHooks {
                speak: Some(Arc::new(move |t: &str| { log.lock().unwrap().push(t.to_string()); sp.store(true, Ordering::SeqCst); })),
                stop_speaking: Some(Arc::new(move || { st.store(true, Ordering::SeqCst); sp3.store(false, Ordering::SeqCst); })),
                is_speaking: Some(Arc::new(move || sp2.load(Ordering::SeqCst))),
                ..Default::default()
            });
        }
        let stt: Arc<dyn SttEngine> = Arc::new(FakeStt::new(vec![Ok("讲个故事".into()), Ok("打开音乐".into()), Ok("停止".into())]));
        let (tx, rx) = mpsc::unbounded_channel::<Vec<f32>>();
        let cancel = CancellationToken::new();
        let mut ev = core.subscribe();
        let c2 = core.clone();
        let task = tokio::spawn(async move { run_live_loop(c2, stt, SttConfig::default(), LiveConfig { silence_ms: 200, ..Default::default() }, rx, cancel).await });
        feed_utterance(&tx).await;
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::LiveState { state, .. } if state == "speaking"), 3000).await.is_some());
        assert!(speaking.load(Ordering::SeqCst));
        // User speaks over the assistant: speaking must stop immediately and the new command must run.
        for _ in 0..10 { let _ = tx.send(vec![0.2f32; 320]); }
        for _ in 0..100 { let _ = tx.send(vec![0.0f32; 320]); }
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::TaskFinished { summary, .. } if summary == "好的"), 3000).await.is_some());
        assert!(stopped.load(Ordering::SeqCst), "barge-in must stop current TTS");
        let prompts: Vec<String> = store.list_tasks(None).into_iter().map(|t| t.prompt).collect();
        assert!(prompts.contains(&"打开音乐".to_string()), "prompts={prompts:?}");
        feed_utterance(&tx).await;
        let res = tokio::time::timeout(Duration::from_secs(3), task).await.expect("loop should end").unwrap();
        assert!(res.is_ok(), "{res:?}");
    }

    #[tokio::test]
    async fn live_loop_merges_quick_continuation_instead_of_running_half_prompt() {
        let mut backend = ScriptedBackend::new(vec![vec!["正在思考".into(), "done \"原理一\"".into()], vec!["done \"原理二\"".into()]]);
        Arc::get_mut(&mut backend).unwrap().delay_ms = 900;
        let (core, _p, store, _d) = test_core_with(Mode::DryRun, backend.clone(), |c| { c.tts.engine = TtsEngineKind::Off; });
        let stt: Arc<dyn SttEngine> = Arc::new(FakeStt::new(vec![Ok("请解释一下相对论的基本原理".into()), Ok("越简单越好".into()), Ok("停止".into())]));
        let (tx, rx) = mpsc::unbounded_channel::<Vec<f32>>();
        let cancel = CancellationToken::new();
        let mut ev = core.subscribe();
        let c2 = core.clone();
        let task = tokio::spawn(async move { run_live_loop(c2, stt, SttConfig::default(), LiveConfig { silence_ms: 200, ..Default::default() }, rx, cancel).await });
        // First half ends (soft endpoint) and the task is still thinking.
        feed_utterance(&tx).await;
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::LiveState { state, .. } if state == "thinking"), 2000).await.is_some());
        // User immediately continues the same request.
        feed_utterance(&tx).await;
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::TaskFinished { summary, .. } if summary == "原理二"), 5000).await.is_some());
        let prompts: Vec<String> = store.list_tasks(None).into_iter().map(|t| t.prompt).collect();
        assert!(prompts.iter().any(|p| p == "请解释一下相对论的基本原理，越简单越好"), "prompts={prompts:?}");
        assert!(!prompts.iter().any(|p| p == "越简单越好"), "continuation must not run as a half prompt");
        feed_utterance(&tx).await;
        let res = tokio::time::timeout(Duration::from_secs(3), task).await.expect("loop should end").unwrap();
        assert!(res.is_ok(), "{res:?}");
    }

    #[tokio::test]
    async fn live_loop_processes_finalized_transcripts_in_utterance_order() {
        struct SlowStt { calls: std::sync::atomic::AtomicUsize }
        impl SttEngine for SlowStt {
            fn id(&self) -> &'static str { "slow-fake" }
            fn label(&self) -> String { "慢转写".into() }
            fn transcribe<'a>(&'a self, _wav: &'a [u8], _sr: u32, _lang: &'a str, _hot: &'a [String]) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
                let n = self.calls.fetch_add(1, Ordering::SeqCst);
                Box::pin(async move {
                    if n == 0 {
                        tokio::time::sleep(Duration::from_millis(450)).await;
                        Ok("第一句。".into())
                    } else {
                        Ok("第二句。".into())
                    }
                })
            }
        }
        let backend = ScriptedBackend::new(vec![vec!["done \"一\"".into()], vec!["done \"二\"".into()]]);
        let (core, _p, store, _d) = test_core_with(Mode::DryRun, backend, |c| { c.tts.engine = TtsEngineKind::Off; });
        let stt: Arc<dyn SttEngine> = Arc::new(SlowStt { calls: std::sync::atomic::AtomicUsize::new(0) });
        let (tx, rx) = mpsc::unbounded_channel::<Vec<f32>>();
        let cancel = CancellationToken::new();
        let mut ev = core.subscribe();
        let c2 = core.clone();
        let cancel2 = cancel.clone();
        let task = tokio::spawn(async move { run_live_loop(c2, stt, SttConfig::default(), LiveConfig { silence_ms: 200, ..Default::default() }, rx, cancel2).await });
        feed_utterance(&tx).await;
        feed_utterance(&tx).await;
        let got = wait_for(&mut ev, |e| matches!(e, CoreEvent::TaskFinished { .. }), 5000).await;
        assert!(got.is_some(), "second utterance should finish");
        tokio::time::sleep(Duration::from_millis(200)).await;
        let prompts: Vec<String> = store.list_tasks(None).into_iter().map(|t| t.prompt).collect();
        assert_eq!(prompts, vec!["第二句".to_string(), "第一句".to_string()], "second utterance must not be submitted before the first one");
        cancel.cancel();
        let res = tokio::time::timeout(Duration::from_secs(2), task).await.expect("loop should exit on cancel").unwrap();
        assert!(res.is_ok(), "{res:?}");
    }

    #[tokio::test]
    async fn live_loop_streams_partial_transcripts_to_ui() {
        let backend = ScriptedBackend::new(vec![vec!["done \"好的\"".into()]]);
        let (core, _p, _store, _d) = test_core_with(Mode::DryRun, backend, |c| { c.tts.engine = TtsEngineKind::Off; });
        let stt: Arc<dyn SttEngine> = Arc::new(StreamingFakeStt::new(vec!["帮我打开微信"]));
        let (tx, rx) = mpsc::unbounded_channel::<Vec<f32>>();
        let cancel = CancellationToken::new();
        let cancel2 = cancel.clone();
        let mut ev = core.subscribe();
        let c2 = core.clone();
        let task = tokio::spawn(async move { run_live_loop(c2, stt, SttConfig::default(), LiveConfig { silence_ms: 200, ..Default::default() }, rx, cancel2).await });
        feed_utterance(&tx).await;
        let partial = wait_for(&mut ev, |e| matches!(e, CoreEvent::LiveState { state, detail } if state == "listening" && detail.as_deref() == Some("帮我打开微信")), 2000).await;
        assert!(partial.is_some(), "partial transcript should be shown while listening");
        assert!(wait_for(&mut ev, |e| matches!(e, CoreEvent::TaskFinished { .. }), 3000).await.is_some());
        cancel.cancel();
        let res = tokio::time::timeout(Duration::from_secs(2), task).await.expect("loop should exit on cancel").unwrap();
        assert!(res.is_ok(), "{res:?}");
    }
}
