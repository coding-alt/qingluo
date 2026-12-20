//! Speech output: system voices (macOS `say` / Windows SAPI), OpenAI-compatible `/audio/speech`,
//! and an interruption-aware service used by the app.

use crate::config::{TtsConfig, TtsEngine as TtsEngineKind};
use crate::voice::edge_tts::{EdgeTts, DEFAULT_EDGE_VOICE};
use rodio::Source;
use serde::Serialize;
use crate::redact::scrub;
use std::future::Future;
use std::pin::Pin;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tokio_util::sync::CancellationToken;

pub trait TtsEngine: Send + Sync {
    fn name(&self) -> String;
    /// Speaks the text; resolves when finished or when `cancel` fires / `stop()` is called.
    fn speak<'a>(&'a self, text: &'a str, cancel: &'a CancellationToken) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;
    fn stop(&self);
}

// ---------- system voices ----------

struct SystemTtsInner {
    voice: Option<String>,
    speed: f32,
    /// Set by `stop()`; polled by the speaking loop of whichever process is active.
    interrupt: AtomicBool,
}

#[derive(Clone)]
pub struct SystemTts {
    inner: Arc<SystemTtsInner>,
}

impl SystemTts {
    pub fn new(voice: Option<String>, speed: f32) -> Self {
        let voice = voice.map(|v| v.trim().to_string()).filter(|v| !v.is_empty() && v != "系统默认");
        Self { inner: Arc::new(SystemTtsInner { voice, speed: if speed > 0.1 { speed } else { 1.0 }, interrupt: AtomicBool::new(false) }) }
    }
}

impl SystemTtsInner {
    #[cfg(target_os = "macos")]
    fn spawn(&self, text: &str) -> Result<Child, String> {
        let rate = ((self.speed * 180.0).round() as i32).clamp(80, 400);
        let mut cmd = Command::new("say");
        if let Some(v) = &self.voice { cmd.arg("-v").arg(v); }
        cmd.arg("-r").arg(rate.to_string()).arg("--").arg(text);
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        cmd.spawn().map_err(|e| format!("无法调用系统语音：{e}"))
    }

    #[cfg(target_os = "windows")]
    fn spawn(&self, text: &str) -> Result<Child, String> {
        let rate = (((self.speed - 1.0) * 5.0).round() as i32).clamp(-10, 10);
        let mut script = String::from("Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; ");
        if let Some(v) = &self.voice {
            let safe = v.replace('\'', "''");
            script.push_str(&format!("try {{ $s.SelectVoice('{safe}') }} catch {{}}; "));
        } else {
            script.push_str("$zh = $s.GetInstalledVoices() | Where-Object { $_.VoiceInfo.Culture.Name -like 'zh*' } | Select-Object -First 1; if ($zh) { $s.SelectVoice($zh.VoiceInfo.Name) }; ");
        }
        script.push_str(&format!("$s.Rate = {rate}; $s.Speak($env:QINGLUO_TTS_TEXT)"));
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script]);
        cmd.env("QINGLUO_TTS_TEXT", text);
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        cmd.spawn().map_err(|e| format!("无法调用系统语音：{e}"))
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    fn spawn(&self, _text: &str) -> Result<Child, String> {
        Err("当前系统不支持系统语音播报。".into())
    }

    #[cfg(target_os = "macos")]
    fn speak_via_native(&self, text: &str, cancel: &CancellationToken) -> Option<Result<(), String>> {
        if !crate::voice::native_audio::native_running() {
            return None;
        }
        let path = std::env::temp_dir().join(format!("qingluo-tts-{}.wav", uuid::Uuid::new_v4()));
        let rate = ((self.speed * 180.0).round() as i32).clamp(80, 400);
        let mut cmd = Command::new("say");
        if let Some(v) = &self.voice { cmd.arg("-v").arg(v); }
        cmd.arg("-r").arg(rate.to_string())
            .args(["--file-format=WAVE", "--data-format=LEI16@22050", "-o"])
            .arg(&path)
            .arg("--")
            .arg(text);
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        self.interrupt.store(false, Ordering::SeqCst);
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => return Some(Err(format!("无法调用系统语音：{e}"))),
        };
        loop {
            if cancel.is_cancelled() || self.interrupt.load(Ordering::SeqCst) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&path);
                return Some(Ok(()));
            }
            match child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        let _ = std::fs::remove_file(&path);
                        return Some(Err("系统语音合成失败。".into()));
                    }
                    break;
                }
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(25)),
                Err(e) => {
                    let _ = std::fs::remove_file(&path);
                    return Some(Err(format!("系统语音合成失败：{e}")));
                }
            }
        }
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                return Some(Err(format!("读取系统语音失败：{e}")));
            }
        };
        let _ = std::fs::remove_file(&path);
        let (mono, rate) = match decode_mono_audio(&bytes) {
            Ok(v) => v,
            Err(e) => return Some(Err(e)),
        };
        let stopped = || cancel.is_cancelled() || self.interrupt.load(Ordering::SeqCst);
        if play_mono_native_blocking(&mono, rate, &stopped) {
            Some(Ok(()))
        } else {
            Some(Err("系统语音播放失败。".into()))
        }
    }

    fn speak_blocking(&self, text: &str, cancel: &CancellationToken) -> Result<(), String> {
        if text.trim().is_empty() { return Ok(()); }
        #[cfg(target_os = "macos")]
        if let Some(r) = self.speak_via_native(text, cancel) {
            return r;
        }
        self.interrupt.store(false, Ordering::SeqCst);
        let mut child = self.spawn(text)?;
        loop {
            if cancel.is_cancelled() || self.interrupt.load(Ordering::SeqCst) {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(25)),
                Err(_) => break,
            }
        }
        Ok(())
    }

    fn stop(&self) {
        self.interrupt.store(true, Ordering::SeqCst);
    }
}

impl TtsEngine for SystemTts {
    fn name(&self) -> String { "系统语音".into() }

    fn speak<'a>(&'a self, text: &'a str, cancel: &'a CancellationToken) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            let inner = self.inner.clone();
            let text = text.to_string();
            let c = cancel.clone();
            tokio::task::spawn_blocking(move || inner.speak_blocking(&text, &c)).await.map_err(|e| format!("语音播报任务异常：{e}"))?
        })
    }

    fn stop(&self) { self.inner.stop(); }
}

// ---------- cloud voices + local playback ----------

fn decode_mono_audio(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    let mut decoder = rodio::Decoder::new(std::io::Cursor::new(bytes.to_vec())).map_err(|e| format!("无法解码语音：{e}"))?;
    let channels = decoder.channels().max(1) as usize;
    let rate = decoder.sample_rate().max(1);
    let raw: Vec<f32> = decoder.by_ref().map(|s| s as f32 / 32768.0).collect();
    let mono = if channels <= 1 {
        raw
    } else {
        raw.chunks(channels).map(|c| c.iter().sum::<f32>() / channels as f32).collect()
    };
    Ok((mono, rate))
}

fn play_mono_native_blocking(mono: &[f32], rate: u32, should_stop: &dyn Fn() -> bool) -> bool {
    if !crate::voice::native_audio::native_running() {
        return false;
    }
    let resampled = crate::voice::audio::resample_mono(mono, rate.max(1), 48000);
    crate::voice::native_audio::play_mono_blocking(&resampled, should_stop)
}

pub(crate) fn play_mp3_blocking(bytes: &[u8], stop: &Arc<AtomicBool>) -> Result<(), String> {
    let stopped = || stop.load(Ordering::SeqCst);
    if crate::voice::native_audio::native_running() {
        let (mono, rate) = decode_mono_audio(bytes)?;
        if play_mono_native_blocking(&mono, rate, &stopped) {
            return Ok(());
        }
    }
    let (_stream, handle) = rodio::OutputStream::try_default().map_err(|e| format!("无法打开扬声器：{e}"))?;
    let sink = rodio::Sink::try_new(&handle).map_err(|e| format!("无法播放语音：{e}"))?;
    let decoder = rodio::Decoder::new(std::io::Cursor::new(bytes.to_vec())).map_err(|e| format!("无法解码语音：{e}"))?;
    sink.append(decoder);
    while !sink.empty() {
        if stop.load(Ordering::SeqCst) { sink.stop(); break; }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    Ok(())
}

struct CloudTtsInner {
    base_url: String,
    api_key: Option<String>,
    model: String,
    voice: String,
    speed: f32,
    http: reqwest::Client,
    secrets: Vec<String>,
    interrupt: Arc<AtomicBool>,
}

#[derive(Clone)]
pub struct OpenAiCompatTts {
    inner: Arc<CloudTtsInner>,
}

impl OpenAiCompatTts {
    pub fn new(base_url: &str, api_key: Option<String>, model: &str, voice: &str, speed: f32) -> Result<Self, String> {
        let base_url = base_url.trim().trim_end_matches('/').to_string();
        if base_url.is_empty() { return Err("还没有填写语音播报服务的接口地址。".into()); }
        if !(base_url.starts_with("http://") || base_url.starts_with("https://")) { return Err("语音播报接口地址需要以 http:// 或 https:// 开头。".into()); }
        let key = api_key.filter(|k| !k.trim().is_empty());
        Ok(Self { inner: Arc::new(CloudTtsInner {
            base_url,
            secrets: key.iter().cloned().collect(),
            api_key: key,
            model: if model.trim().is_empty() { "FunAudioLLM/CosyVoice2-0.5B".into() } else { model.trim().to_string() },
            voice: if voice.trim().is_empty() { "FunAudioLLM/CosyVoice2-0.5B:alex".into() } else { voice.trim().to_string() },
            speed: if speed > 0.1 { speed } else { 1.0 },
            http: crate::providers::build_http_client(),
            interrupt: Arc::new(AtomicBool::new(false)),
        }) })
    }

    fn endpoint(&self) -> String {
        if self.inner.base_url.ends_with("/audio/speech") { self.inner.base_url.clone() } else { format!("{}/audio/speech", self.inner.base_url) }
    }
}

impl TtsEngine for OpenAiCompatTts {
    fn name(&self) -> String { format!("云端播报 · {}", self.inner.model) }

    fn speak<'a>(&'a self, text: &'a str, cancel: &'a CancellationToken) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            let text = text.trim();
            if text.is_empty() { return Ok(()); }
            self.inner.interrupt.store(false, Ordering::SeqCst);
            let body = serde_json::json!({"model": self.inner.model, "input": text, "voice": self.inner.voice, "speed": self.inner.speed, "response_format": "mp3"});
            let mut rb = self.inner.http.post(self.endpoint()).timeout(std::time::Duration::from_secs(60)).json(&body);
            if let Some(k) = &self.inner.api_key { rb = rb.bearer_auth(k); }
            let resp = rb.send().await.map_err(|e| format!("语音播报请求失败：{}", scrub(&e.to_string(), &self.inner.secrets)))?;
            let status = resp.status();
            if !status.is_success() {
                let t = resp.text().await.unwrap_or_default();
                return Err(format!("语音播报失败（HTTP {}）：{}", status.as_u16(), scrub(&t.chars().take(160).collect::<String>(), &self.inner.secrets)));
            }
            let bytes = resp.bytes().await.map_err(|e| format!("读取语音失败：{e}"))?.to_vec();
            if bytes.is_empty() { return Err("语音播报服务返回了空音频。".into()); }
            let flag = self.inner.interrupt.clone();
            let flag_watch = flag.clone();
            let c = cancel.clone();
            let watcher = tokio::spawn(async move {
                c.cancelled().await;
                flag_watch.store(true, Ordering::SeqCst);
            });
            let res = tokio::task::spawn_blocking(move || play_mp3_blocking(&bytes, &flag)).await.map_err(|e| format!("语音播放任务异常：{e}"));
            watcher.abort();
            res?
        })
    }

    fn stop(&self) { self.inner.interrupt.store(true, Ordering::SeqCst); }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SystemVoice {
    pub id: String,
    pub name: String,
    pub lang: String,
}

/// Parses macOS `say -v ?` output, keeping Chinese voices. Multi-word voice names such as
/// `Eddy (中文（中国大陆）)` are kept intact as the id, and the greeting comment is reduced
/// to the short voice name (e.g. `婷婷`) for display.
pub fn parse_say_voices(output: &str) -> Vec<SystemVoice> {
    let mut out = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() { continue; }
        let (head, comment) = match line.split_once('#') {
            Some((h, c)) => (h.trim(), c.trim()),
            None => (line, ""),
        };
        let parts: Vec<&str> = head.split_whitespace().collect();
        let Some(lang_idx) = parts.iter().position(|t| t.starts_with("zh_") || t.starts_with("zh-")) else { continue; };
        let id = parts[..lang_idx].join(" ");
        if id.is_empty() { continue; }
        let lang = parts[lang_idx].to_string();
        let raw_name = if let Some(pos) = comment.find("我叫") {
            &comment[pos + "我叫".len()..]
        } else { comment };
        let short = raw_name.split(['。', '！', '!', '，', ',']).next().unwrap_or("").trim().to_string();
        let name = if short.is_empty() { id.clone() } else { short };
        out.push(SystemVoice { id, name, lang });
    }
    out
}

pub fn list_system_voices() -> Vec<SystemVoice> {
    #[cfg(target_os = "macos")]
    {
        match Command::new("say").args(["-v", "?"]).output() {
            Ok(o) => parse_say_voices(&String::from_utf8_lossy(&o.stdout)),
            Err(_) => Vec::new(),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        Vec::new()
    }
}

pub fn build_tts(cfg: &TtsConfig, key: Option<String>) -> Result<Arc<dyn TtsEngine>, String> {
    match cfg.engine {
        TtsEngineKind::Off => Err("语音播报已关闭，请先在「设置 → 语音」开启。".into()),
        TtsEngineKind::Edge => {
            let voice = if cfg.edge_voice.trim().is_empty() { DEFAULT_EDGE_VOICE } else { cfg.edge_voice.trim() };
            Ok(Arc::new(EdgeTts::new(voice, cfg.speed)))
        }
        TtsEngineKind::Mac => Ok(Arc::new(SystemTts::new(Some(cfg.mac_voice.clone()), cfg.speed))),
        TtsEngineKind::Cloud => {
            let key = key.filter(|k| !k.trim().is_empty());
            if key.is_none() && cfg.provider != "custom" && cfg.provider != "ollama" && cfg.provider != "lmstudio" {
                return Err("还没有填写语音播报服务的 API Key。".into());
            }
            Ok(Arc::new(OpenAiCompatTts::new(&cfg.base_url, key, &cfg.model, &cfg.voice, cfg.speed)?))
        }
    }
}

// ---------- interruption-aware service ----------

pub struct TtsService {
    engine: RwLock<Arc<dyn TtsEngine>>,
    gen: AtomicU64,
    current_cancel: Mutex<Option<CancellationToken>>,
    speaking: AtomicBool,
}

impl TtsService {
    pub fn new(engine: Arc<dyn TtsEngine>) -> Self {
        Self { engine: RwLock::new(engine), gen: AtomicU64::new(0), current_cancel: Mutex::new(None), speaking: AtomicBool::new(false) }
    }

    pub fn set_engine(&self, engine: Arc<dyn TtsEngine>) {
        self.stop();
        *self.engine.write().unwrap() = engine;
    }

    /// Starts speaking `text`, interrupting whatever was being said before.
    pub fn speak(self: &Arc<Self>, text: &str) {
        let text = text.trim().to_string();
        if text.is_empty() { return; }
        self.stop();
        let g = self.gen.fetch_add(1, Ordering::SeqCst) + 1;
        let token = CancellationToken::new();
        *self.current_cancel.lock().unwrap() = Some(token.clone());
        let engine = self.engine.read().unwrap().clone();
        let svc = self.clone();
        self.speaking.store(true, Ordering::SeqCst);
        tokio::spawn(async move {
            let res = engine.speak(&text, &token).await;
            if svc.gen.load(Ordering::SeqCst) == g {
                svc.speaking.store(false, Ordering::SeqCst);
                svc.current_cancel.lock().unwrap().take();
            }
            if let Err(e) = res { eprintln!("语音播报失败：{e}"); }
        });
    }

    pub fn stop(&self) {
        self.gen.fetch_add(1, Ordering::SeqCst);
        if let Some(t) = self.current_cancel.lock().unwrap().take() { t.cancel(); }
        let engine = self.engine.read().unwrap().clone();
        engine.stop();
        crate::voice::native_audio::stop_playback();
        self.speaking.store(false, Ordering::SeqCst);
    }

    pub fn is_speaking(&self) -> bool { self.speaking.load(Ordering::SeqCst) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::stt::test_util::serve_raw;

    type Log = Arc<Mutex<Vec<String>>>;

    struct FakeTts { log: Log }

    impl TtsEngine for FakeTts {
        fn name(&self) -> String { "假语音".into() }
        fn speak<'a>(&'a self, text: &'a str, cancel: &'a CancellationToken) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
            Box::pin(async move {
                self.log.lock().unwrap().push(format!("start:{text}"));
                tokio::select! {
                    _ = cancel.cancelled() => { self.log.lock().unwrap().push(format!("cancelled:{text}")); }
                    _ = tokio::time::sleep(std::time::Duration::from_secs(5)) => { self.log.lock().unwrap().push(format!("finished:{text}")); }
                }
                Ok(())
            })
        }
        fn stop(&self) { self.log.lock().unwrap().push("stop".into()); }
    }

    async fn wait_log(log: &Log, pred: impl Fn(&[String]) -> bool, ms: u64) -> Vec<String> {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(ms);
        loop {
            let cur = log.lock().unwrap().clone();
            if pred(&cur) { return cur; }
            if tokio::time::Instant::now() > deadline { return cur; }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }

    #[tokio::test]
    async fn new_speech_interrupts_previous_and_stop_cancels() {
        let log: Log = Arc::new(Mutex::new(vec![]));
        let svc = Arc::new(TtsService::new(Arc::new(FakeTts { log: log.clone() })));
        svc.speak("第一句");
        let l = wait_log(&log, |l| l.iter().any(|x| x == "start:第一句"), 500).await;
        assert!(l.contains(&"start:第一句".to_string()), "{l:?}");
        assert!(svc.is_speaking());
        svc.speak("第二句");
        let l = wait_log(&log, |l| l.iter().any(|x| x == "start:第二句") && l.iter().any(|x| x == "cancelled:第一句"), 500).await;
        assert!(l.contains(&"cancelled:第一句".to_string()), "{l:?}");
        assert!(l.contains(&"start:第二句".to_string()), "{l:?}");
        svc.stop();
        assert!(!svc.is_speaking());
        let l = wait_log(&log, |l| l.iter().any(|x| x == "cancelled:第二句"), 500).await;
        assert!(l.contains(&"cancelled:第二句".to_string()), "{l:?}");
        assert!(l.iter().filter(|x| *x == "stop").count() >= 2);
    }

    #[test]
    fn build_tts_validates_engine_choices() {
        let mut cfg = TtsConfig::default();
        let edge = build_tts(&cfg, None).unwrap();
        assert!(edge.name().contains("Edge-TTS"));
        assert!(edge.name().contains("zh-CN-XiaoxiaoNeural"));
        cfg.engine = TtsEngineKind::Mac;
        let sys = build_tts(&cfg, None).unwrap();
        assert_eq!(sys.name(), "系统语音");
        cfg.engine = TtsEngineKind::Cloud;
        cfg.provider = "siliconflow".into();
        assert!(build_tts(&cfg, None).err().unwrap().contains("API Key"));
        assert!(build_tts(&cfg, Some("sk-x".into())).is_ok());
        cfg.base_url = "".into();
        assert!(build_tts(&cfg, Some("sk-x".into())).is_err());
        cfg.engine = TtsEngineKind::Off;
        assert!(build_tts(&cfg, None).is_err());
    }

    #[test]
    fn parse_say_voices_filters_chinese() {
        let sample = "Tingting             zh_CN    # 婷婷\nAlex                 en_US    # Alex\nSinji                zh_HK    # 善怡\n";
        let voices = parse_say_voices(sample);
        assert_eq!(voices.len(), 2);
        assert_eq!(voices[0], SystemVoice { id: "Tingting".into(), name: "婷婷".into(), lang: "zh_CN".into() });
        assert_eq!(voices[1].id, "Sinji");
        let multi = parse_say_voices("Eddy (中文（中国大陆）)     zh_CN    # 你好！我叫Eddy。\n");
        assert_eq!(multi.len(), 1);
        assert_eq!(multi[0].id, "Eddy (中文（中国大陆）)");
        assert_eq!(multi[0].name, "Eddy");
        assert_eq!(multi[0].lang, "zh_CN");
    }

    #[tokio::test]
    async fn cloud_tts_posts_speech_request_and_scrubs_errors() {
        let (port, cap) = serve_raw("401 Unauthorized", "application/json", r#"{"error":"bad key sk-secret-123456789"}"#).await;
        let tts = OpenAiCompatTts::new(&format!("http://127.0.0.1:{port}/v1"), Some("sk-secret-123456789".into()), "cosy", "voice-a", 1.2).unwrap();
        let err = tts.speak("你好", &CancellationToken::new()).await.unwrap_err();
        assert!(err.contains("401"), "{err}");
        assert!(!err.contains("sk-secret-123456789"), "{err}");
        let raw = cap.lock().await;
        let s = String::from_utf8_lossy(&raw);
        assert!(s.starts_with("POST /v1/audio/speech "), "{}", s.lines().next().unwrap_or(""));
        assert!(s.contains("\"input\":\"你好\""));
        assert!(s.contains("\"voice\":\"voice-a\""));
        assert!(s.contains("\"response_format\":\"mp3\""));
    }
}
