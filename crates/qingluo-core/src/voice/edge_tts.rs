//! Native Edge-TTS client (Microsoft Edge read-aloud WebSocket protocol).
//! No API key required; falls back to the system voice on macOS when offline/unreachable.

use crate::voice::tts::{play_mp3_blocking, SystemTts, TtsEngine};
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use crate::voice::edge_drm::generate_sec_ms_gec_v2;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

pub const DEFAULT_EDGE_VOICE: &str = "zh-CN-XiaoxiaoNeural";
const TRUSTED_CLIENT_TOKEN: &str = "6A5AA1D4EAFF4E9FB37E23D68491D6F4";
const CHROMIUM_FULL_VERSION: &str = "143.0.3650.75";
const EDGE_WSS: &str = "wss://speech.platform.bing.com/consumer/speech/synthesize/readaloud/edge/v1";
const SEC_MS_GEC_VERSION: &str = "2-143.0.3650.75";
const OUTPUT_FORMAT: &str = "audio-24khz-48kbitrate-mono-mp3";

#[derive(Debug, Clone, Serialize)]
pub struct EdgeVoice {
    pub id: &'static str,
    pub label: &'static str,
    pub note: &'static str,
}

pub const EDGE_VOICES: &[EdgeVoice] = &[
    EdgeVoice { id: "zh-CN-XiaoxiaoNeural", label: "晓晓", note: "温暖自然女声（默认）" },
    EdgeVoice { id: "zh-CN-XiaoyiNeural", label: "晓伊", note: "活泼女声" },
    EdgeVoice { id: "zh-CN-YunxiNeural", label: "云希", note: "阳光男声" },
    EdgeVoice { id: "zh-CN-YunjianNeural", label: "云健", note: "沉稳男声" },
    EdgeVoice { id: "zh-CN-YunyangNeural", label: "云扬", note: "专业播报男声" },
    EdgeVoice { id: "zh-CN-XiaochenNeural", label: "晓辰", note: "自然女声" },
    EdgeVoice { id: "zh-HK-HiuMaanNeural", label: "曉曼（粤语）", note: "粤语女声" },
    EdgeVoice { id: "zh-TW-HsiaoChenNeural", label: "曉臻（台湾国语）", note: "台湾国语女声" },
];

pub fn edge_voices() -> Vec<EdgeVoice> {
    EDGE_VOICES.to_vec()
}

/// Sec-MS-GEC v2 token (CS64-SHA256) using Windows file time floored to 5 minutes.
pub fn gec_token(unix_secs: i64) -> String {
    generate_sec_ms_gec_v2(unix_secs)
}

pub fn edge_ws_url(unix_secs: i64, connection_id: &str) -> String {
    format!(
        "{EDGE_WSS}?TrustedClientToken={TRUSTED_CLIENT_TOKEN}&Sec-MS-GEC={}&Sec-MS-GEC-Version={SEC_MS_GEC_VERSION}&ConnectionId={connection_id}",
        gec_token(unix_secs)
    )
}

pub fn escape_ssml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn rate_percent(speed: f32) -> String {
    let pct = ((speed.clamp(0.5, 2.0) - 1.0) * 100.0).round() as i32;
    if pct >= 0 {
        format!("+{pct}%")
    } else {
        format!("{pct}%")
    }
}

pub fn build_speech_config() -> String {
    serde_json::json!({
        "context": {
            "synthesis": {
                "audio": {
                    "metadataoptions": { "sentenceBoundaryEnabled": "false", "wordBoundaryEnabled": "false" },
                    "outputFormat": OUTPUT_FORMAT
                }
            }
        }
    })
    .to_string()
}

pub fn build_ssml(voice: &str, speed: f32, text: &str) -> String {
    format!(
        "<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='en-US'><voice name='{voice}'><prosody pitch='+0Hz' rate='{}' volume='+0%'>{}</prosody></voice></speak>",
        rate_percent(speed),
        escape_ssml(text)
    )
}

/// Binary frames start with a big-endian u16 header length followed by header text and audio payload.
pub fn extract_audio_payload(frame: &[u8]) -> Option<&[u8]> {
    if frame.len() < 2 {
        return None;
    }
    let header_len = u16::from_be_bytes([frame[0], frame[1]]) as usize;
    let start = 2usize.checked_add(header_len)?;
    if start > frame.len() {
        return None;
    }
    Some(&frame[start..])
}

fn user_agent() -> String {
    let major = CHROMIUM_FULL_VERSION.split('.').next().unwrap_or("143");
    format!(
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 Safari/537.36 Edg/{major}.0.0.0"
    )
}

fn edge_timestamp() -> String {
    chrono::Utc::now().format("%a %b %d %Y %H:%M:%S GMT+0000 (Coordinated Universal Time)").to_string()
}

async fn wait_flag(flag: &AtomicBool) {
    loop {
        if flag.load(Ordering::SeqCst) {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

pub struct EdgeTts {
    voice: String,
    speed: f32,
    interrupt: Arc<AtomicBool>,
    endpoint: String,
    fallback: Option<Arc<dyn TtsEngine>>,
}

impl EdgeTts {
    pub fn new(voice: &str, speed: f32) -> Self {
        let v = if voice.trim().is_empty() { DEFAULT_EDGE_VOICE } else { voice.trim() };
        let speed = if speed > 0.1 { speed } else { 1.0 };
        let fallback: Option<Arc<dyn TtsEngine>> = if cfg!(target_os = "macos") {
            Some(Arc::new(SystemTts::new(None, speed)))
        } else {
            None
        };
        Self { voice: v.to_string(), speed, interrupt: Arc::new(AtomicBool::new(false)), endpoint: EDGE_WSS.to_string(), fallback }
    }

    #[cfg(test)]
    pub fn with_endpoint(voice: &str, speed: f32, endpoint: &str, fallback: Option<Arc<dyn TtsEngine>>) -> Self {
        let mut s = Self::new(voice, speed);
        s.endpoint = endpoint.to_string();
        s.fallback = fallback;
        s
    }

    async fn synthesize(&self, text: &str, cancel: &CancellationToken) -> Result<Vec<u8>, String> {
        let conn_id = uuid::Uuid::new_v4().to_string();
        let url = if self.endpoint == EDGE_WSS {
            edge_ws_url(chrono::Utc::now().timestamp(), &conn_id)
        } else {
            format!("{}?ConnectionId={conn_id}", self.endpoint.trim_end_matches('/'))
        };
        let mut req = url.into_client_request().map_err(|e| format!("无法创建 Edge-TTS 连接请求：{e}"))?;
        {
            let h = req.headers_mut();
            h.insert("User-Agent", HeaderValue::from_str(&user_agent()).map_err(|e| e.to_string())?);
            h.insert("Accept-Encoding", HeaderValue::from_static("gzip, deflate, br"));
            h.insert("Accept-Language", HeaderValue::from_static("en-US,en;q=0.9"));
            h.insert("Pragma", HeaderValue::from_static("no-cache"));
            h.insert("Cache-Control", HeaderValue::from_static("no-cache"));
            h.insert("Origin", HeaderValue::from_static("chrome-extension://jdiccldimpdaibmpdkjnbmckianbfold"));
            h.insert("Sec-WebSocket-Version", HeaderValue::from_static("13"));
        }
        let connect = tokio_tungstenite::connect_async(req);
        let (mut ws, _) = tokio::select! {
            _ = cancel.cancelled() => return Err("已停止".into()),
            _ = wait_flag(&self.interrupt) => return Err("已停止".into()),
            r = tokio::time::timeout(std::time::Duration::from_secs(15), connect) => {
                match r {
                    Err(_) => return Err("连接 Edge-TTS 超时".into()),
                    Ok(Err(e)) => return Err(format!("连接 Edge-TTS 失败：{e}")),
                    Ok(Ok(v)) => v,
                }
            }
        };
        let ts = edge_timestamp();
        let config_msg = format!("X-Timestamp:{ts}\r\nContent-Type:application/json; charset=utf-8\r\nPath:speech.config\r\n\r\n{}", build_speech_config());
        ws.send(Message::Text(config_msg.into())).await.map_err(|e| format!("发送语音配置失败：{e}"))?;
        let rid = uuid::Uuid::new_v4().simple().to_string();
        let ssml = build_ssml(&self.voice, self.speed, text);
        let ssml_msg = format!("X-RequestId:{rid}\r\nContent-Type:application/ssml+xml\r\nX-Timestamp:{ts}\r\nPath:ssml\r\n\r\n{ssml}");
        ws.send(Message::Text(ssml_msg.into())).await.map_err(|e| format!("发送语音文本失败：{e}"))?;
        let mut audio: Vec<u8> = Vec::new();
        loop {
            tokio::select! {
                _ = cancel.cancelled() => return Err("已停止".into()),
                _ = wait_flag(&self.interrupt) => return Err("已停止".into()),
                msg = ws.next() => match msg {
                    Some(Ok(Message::Binary(b))) => {
                        if let Some(p) = extract_audio_payload(&b) {
                            if !p.is_empty() { audio.extend_from_slice(p); }
                        }
                    }
                    Some(Ok(Message::Text(t))) => {
                        if t.contains("Path:turn.end") { break; }
                    }
                    Some(Ok(Message::Close(_))) | None => {
                        if audio.is_empty() { return Err("Edge-TTS 连接提前关闭".into()); }
                        break;
                    }
                    Some(Ok(_)) => {}
                    Some(Err(e)) => return Err(format!("接收 Edge-TTS 音频失败：{e}")),
                }
            }
        }
        if audio.is_empty() { return Err("Edge-TTS 没有返回音频".into()); }
        Ok(audio)
    }
}

impl TtsEngine for EdgeTts {
    fn name(&self) -> String { format!("Edge-TTS · {}", self.voice) }

    fn speak<'a>(&'a self, text: &'a str, cancel: &'a CancellationToken) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            let text = text.trim();
            if text.is_empty() { return Ok(()); }
            if cancel.is_cancelled() { return Ok(()); }
            self.interrupt.store(false, Ordering::SeqCst);
            match self.synthesize(text, cancel).await {
                Ok(bytes) => {
                    if cancel.is_cancelled() || self.interrupt.load(Ordering::SeqCst) { return Ok(()); }
                    let flag = self.interrupt.clone();
                    let flag_watch = flag.clone();
                    let c = cancel.clone();
                    let watcher = tokio::spawn(async move {
                        c.cancelled().await;
                        flag_watch.store(true, Ordering::SeqCst);
                    });
                    let res = tokio::task::spawn_blocking(move || play_mp3_blocking(&bytes, &flag)).await.map_err(|e| format!("语音播放任务异常：{e}"));
                    watcher.abort();
                    res?
                }
                Err(e) => {
                    if cancel.is_cancelled() || self.interrupt.load(Ordering::SeqCst) { return Ok(()); }
                    if let Some(fb) = &self.fallback {
                        eprintln!("Edge-TTS 失败，改用系统语音：{e}");
                        return fb.speak(text, cancel).await;
                    }
                    Err(e)
                }
            }
        })
    }

    fn stop(&self) { self.interrupt.store(true, Ordering::SeqCst); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Mutex;

    type Log = Arc<Mutex<Vec<String>>>;

    struct FakeTts { log: Log }
    impl TtsEngine for FakeTts {
        fn name(&self) -> String { "fake".into() }
        fn speak<'a>(&'a self, text: &'a str, _cancel: &'a CancellationToken) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
            Box::pin(async move { self.log.lock().unwrap().push(text.to_string()); Ok(()) })
        }
        fn stop(&self) {}
    }

    #[test]
    fn gec_token_is_stable_inside_five_minute_bucket_and_uppercase_hex() {
        let a = gec_token(1_699_999_800);
        let b = gec_token(1_699_999_800 + 299);
        let c = gec_token(1_699_999_800 + 300);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.len(), 16 + 1 + 64);
        assert!(a.chars().all(|ch| ch == '-' || (ch.is_ascii_hexdigit() && !ch.is_ascii_lowercase())));
    }

    #[test]
    fn edge_ws_url_contains_required_query() {
        let url = edge_ws_url(1_700_000_000, "conn-1");
        assert!(url.contains("TrustedClientToken="));
        assert!(url.contains("Sec-MS-GEC="));
        assert!(url.contains("Sec-MS-GEC-Version=2-"));
        assert!(url.contains("ConnectionId=conn-1"));
    }

    #[test]
    fn ssml_escapes_text_and_formats_rate() {
        assert_eq!(escape_ssml("a & <b> \"c\" 'd'"), "a &amp; &lt;b&gt; &quot;c&quot; &apos;d&apos;");
        assert_eq!(rate_percent(1.0), "+0%");
        assert_eq!(rate_percent(1.3), "+30%");
        assert_eq!(rate_percent(0.8), "-20%");
        let ssml = build_ssml("zh-CN-XiaoxiaoNeural", 1.2, "你好 <世界>");
        assert!(ssml.contains("name='zh-CN-XiaoxiaoNeural'"));
        assert!(ssml.contains("rate='+20%'"));
        assert!(ssml.contains("你好 &lt;世界&gt;"));
    }

    #[test]
    fn extract_audio_payload_handles_bad_frames() {
        assert!(extract_audio_payload(&[]).is_none());
        assert!(extract_audio_payload(&[0]).is_none());
        assert!(extract_audio_payload(&[0, 5, 1, 2]).is_none());
        let frame = [0u8, 2, b'h', b'i', 1, 2, 3];
        assert_eq!(extract_audio_payload(&frame), Some(&[1u8, 2, 3][..]));
        let empty = [0u8, 0];
        assert_eq!(extract_audio_payload(&empty), Some(&[][..]));
    }

    #[tokio::test]
    async fn edge_tts_falls_back_to_system_when_unreachable() {
        let log: Log = Arc::new(Mutex::new(vec![]));
        let fake: Arc<dyn TtsEngine> = Arc::new(FakeTts { log: log.clone() });
        let tts = EdgeTts::with_endpoint(DEFAULT_EDGE_VOICE, 1.0, "ws://127.0.0.1:1", Some(fake));
        tts.speak("你好", &CancellationToken::new()).await.unwrap();
        assert_eq!(log.lock().unwrap().as_slice(), &["你好".to_string()]);
    }

    #[tokio::test]
    async fn edge_tts_does_not_fall_back_when_cancelled() {
        let log: Log = Arc::new(Mutex::new(vec![]));
        let fake: Arc<dyn TtsEngine> = Arc::new(FakeTts { log: log.clone() });
        let tts = EdgeTts::with_endpoint(DEFAULT_EDGE_VOICE, 1.0, "ws://127.0.0.1:1", Some(fake));
        let cancel = CancellationToken::new();
        cancel.cancel();
        tts.speak("你好", &cancel).await.unwrap();
        assert!(log.lock().unwrap().is_empty());
    }

    #[tokio::test]
    #[ignore]
    async fn edge_tts_real_synthesis_smoke() {
        let tts = EdgeTts::with_endpoint(DEFAULT_EDGE_VOICE, 1.0, EDGE_WSS, None);
        let cancel = CancellationToken::new();
        let r = tts.synthesize("你好，我是小落。", &cancel).await;
        match r {
            Ok(bytes) => {
                println!("EDGE AUDIO BYTES: {}", bytes.len());
                assert!(bytes.len() > 1000);
            }
            Err(e) => panic!("Edge-TTS real synthesis failed: {e}"),
        }
    }
}
