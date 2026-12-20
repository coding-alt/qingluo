//! Speech-to-text engines: any OpenAI-compatible `/audio/transcriptions` endpoint,
//! a loopback-only whisper-server, and (feature `local-whisper`) whisper.cpp in-process.

use crate::providers::build_http_client;
use crate::redact::scrub;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

/// Streaming recognizer for one live utterance. Audio is appended continuously and the
/// recognizer reports partial text while the user is still talking; `finish` ends the
/// utterance and resolves with the final transcript.
pub trait LiveSttStream: Send {
    fn append(&self, samples: &[f32]);
    fn partial(&self) -> String;
    fn is_done(&self) -> bool { false }
    fn finish(self: Box<Self>) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send>>;
}

pub trait SttEngine: Send + Sync {
    fn id(&self) -> &'static str;
    fn label(&self) -> String;
    fn transcribe<'a>(&'a self, wav: &'a [u8], sample_rate: u32, language: &'a str, hotwords: &'a [String]) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>>;
    /// Interval between partial transcriptions while the user is still speaking.
    fn partial_interval_ms(&self) -> u64 { 1200 }
    /// Blocking preparation (e.g. system permission prompt); call from a blocking thread.
    fn preflight(&self) -> Result<(), String> { Ok(()) }
    /// True when an error is unrecoverable and retrying would keep failing.
    fn is_fatal_error(&self, _msg: &str) -> bool { false }
    /// Starts a live streaming utterance recognizer when the engine supports it.
    fn start_live_stream(&self, _language: &str, _hotwords: &[String]) -> Option<Box<dyn LiveSttStream>> { None }
}

fn clean_text(s: &str) -> String {
    s.trim().trim_matches(|c: char| c == '"').trim().to_string()
}

fn prompt_from_hotwords(hotwords: &[String]) -> String {
    let words: Vec<&str> = hotwords.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).take(40).collect();
    if words.is_empty() { String::new() } else { format!("以下是可能出现的专有名词：{}。", words.join("、")) }
}

pub struct OpenAiCompatStt {
    base_url: String,
    api_key: Option<String>,
    model: String,
    http: reqwest::Client,
    secrets: Vec<String>,
}

impl OpenAiCompatStt {
    pub fn new(base_url: &str, api_key: Option<String>, model: &str) -> Result<Self, String> {
        let base_url = base_url.trim().trim_end_matches('/').to_string();
        if base_url.is_empty() { return Err("还没有填写语音识别服务的接口地址。".into()); }
        if !(base_url.starts_with("http://") || base_url.starts_with("https://")) { return Err("语音识别接口地址需要以 http:// 或 https:// 开头。".into()); }
        let model = if model.trim().is_empty() { "FunAudioLLM/SenseVoiceSmall".to_string() } else { model.trim().to_string() };
        let key = api_key.filter(|k| !k.trim().is_empty());
        Ok(Self { base_url, secrets: key.iter().cloned().collect(), api_key: key, model, http: build_http_client() })
    }

    fn endpoint(&self) -> String {
        if self.base_url.ends_with("/audio/transcriptions") { self.base_url.clone() } else { format!("{}/audio/transcriptions", self.base_url) }
    }
}

impl SttEngine for OpenAiCompatStt {
    fn id(&self) -> &'static str { "cloud" }
    fn label(&self) -> String { format!("云端转写 · {}", self.model) }

    fn transcribe<'a>(&'a self, wav: &'a [u8], sample_rate: u32, language: &'a str, hotwords: &'a [String]) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
        Box::pin(async move {
            let mut form = reqwest::multipart::Form::new()
                .part("file", reqwest::multipart::Part::bytes(wav.to_vec()).file_name("speech.wav").mime_str("audio/wav").map_err(|e| e.to_string())?)
                .text("model", self.model.clone())
                .text("language", if language.is_empty() { "zh".to_string() } else { language.to_string() })
                .text("response_format", "json");
            let prompt = prompt_from_hotwords(hotwords);
            if !prompt.is_empty() { form = form.text("prompt", prompt); }
            let _ = sample_rate;
            let mut rb = self.http.post(self.endpoint()).timeout(Duration::from_secs(45)).multipart(form);
            if let Some(k) = &self.api_key { rb = rb.bearer_auth(k); }
            let resp = rb.send().await.map_err(|e| format!("语音识别请求失败：{}", scrub(&e.to_string(), &self.secrets)))?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                let snippet: String = scrub(&text, &self.secrets).chars().take(200).collect();
                return Err(format!("语音识别失败（HTTP {}）：{}", status.as_u16(), snippet));
            }
            parse_transcription(&text)
        })
    }
}

/// Accepts `{"text": "..."}` and OpenAI verbose JSON (`{"text": "..."}` too); plain text is tolerated.
pub fn parse_transcription(body: &str) -> Result<String, String> {
    let t = body.trim();
    if t.is_empty() { return Ok(String::new()); }
    if t.starts_with('{') {
        let v: serde_json::Value = serde_json::from_str(t).map_err(|e| format!("无法解析转写结果：{e}"))?;
        if let Some(msg) = v.get("error").and_then(|e| e.get("message")).and_then(|m| m.as_str()) {
            return Err(format!("语音识别服务返回错误：{}", msg.chars().take(160).collect::<String>()));
        }
        return Ok(clean_text(v.get("text").and_then(|x| x.as_str()).unwrap_or("")));
    }
    Ok(clean_text(t))
}

pub struct WhisperServerStt {
    base_url: String,
    model: String,
    http: reqwest::Client,
}

/// Only loopback addresses are accepted: whispers of "local" must never leave the machine.
pub fn validate_loopback(base_url: &str) -> Result<String, String> {
    let u = reqwest::Url::parse(base_url.trim()).map_err(|_| "本机 Whisper 服务地址无效，例如 http://127.0.0.1:8080".to_string())?;
    match u.scheme() {
        "http" | "https" => {}
        _ => return Err("本机 Whisper 服务只支持 http:// 或 https:// 地址".into()),
    }
    let host = u.host_str().unwrap_or("");
    let ok = host == "127.0.0.1" || host == "localhost" || host == "::1" || host == "[::1]";
    if !ok { return Err("本机 Whisper 服务只能填写 127.0.0.1 或 localhost 的地址，不能填写其他主机。".into()); }
    Ok(base_url.trim().trim_end_matches('/').to_string())
}

impl WhisperServerStt {
    pub fn new(base_url: &str) -> Result<Self, String> {
        let base_url = validate_loopback(base_url)?;
        let http = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(90))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self { base_url, model: "whisper-server".into(), http })
    }
}

impl SttEngine for WhisperServerStt {
    fn id(&self) -> &'static str { "server" }
    fn label(&self) -> String { format!("本机 Whisper 服务 · {}", self.base_url) }

    fn transcribe<'a>(&'a self, wav: &'a [u8], _sample_rate: u32, language: &'a str, hotwords: &'a [String]) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
        Box::pin(async move {
            let mut form = reqwest::multipart::Form::new()
                .part("file", reqwest::multipart::Part::bytes(wav.to_vec()).file_name("speech.wav").mime_str("audio/wav").map_err(|e| e.to_string())?)
                .text("response_format", "json")
                .text("language", if language.is_empty() { "zh".to_string() } else { language.to_string() });
            let prompt = prompt_from_hotwords(hotwords);
            if !prompt.is_empty() { form = form.text("prompt", prompt); }
            let resp = self.http.post(format!("{}/inference", self.base_url)).multipart(form).send().await.map_err(|e| format!("连接本机 Whisper 服务失败：{e}"))?;
            if resp.status().is_redirection() { return Err("本机 Whisper 服务返回了重定向，已拒绝跟随。".into()); }
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                let snippet: String = text.chars().take(200).collect();
                return Err(format!("本机 Whisper 服务返回 HTTP {}：{}", status.as_u16(), snippet));
            }
            parse_transcription(&text)
        })
    }
}

pub struct LocalWhisperStt {
    model_path: std::path::PathBuf,
    model_label: String,
}

impl LocalWhisperStt {
    pub fn new(model_path: &std::path::Path, model_label: &str) -> Self {
        Self { model_path: model_path.to_path_buf(), model_label: model_label.to_string() }
    }
}

impl SttEngine for LocalWhisperStt {
    fn id(&self) -> &'static str { "local" }
    fn label(&self) -> String { format!("本机离线转写 · {}", self.model_label) }

    fn transcribe<'a>(&'a self, wav: &'a [u8], _sample_rate: u32, language: &'a str, hotwords: &'a [String]) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
        Box::pin(async move {
            let wav = wav.to_vec();
            let path = self.model_path.clone();
            let lang = if language.is_empty() { "zh".to_string() } else { language.to_string() };
            let mut prompt_words: Vec<String> = hotwords.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            prompt_words.truncate(30);
            // Whisper 对中文常输出繁体；用简体提示词把输出拉回简体，同时也让热词（如「小落」）写法稳定。
            let mut parts: Vec<String> = Vec::new();
            if lang.starts_with("zh") { parts.push("以下是普通话的句子，使用简体中文。".to_string()); }
            if !prompt_words.is_empty() { parts.push(prompt_words.join("、")); }
            let prompt = parts.join("");
            tokio::task::spawn_blocking(move || crate::voice::local_whisper::run_file(&path, &wav, &lang, &prompt))
                .await
                .map_err(|e| format!("本机转写任务异常：{e}"))?
        })
    }
}

#[cfg(test)]
pub mod test_util {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Minimal one-shot HTTP server: captures the raw request and replies with the given status/body.
    pub async fn serve_raw(status: &str, content_type: &str, body: &'static str) -> (u16, std::sync::Arc<tokio::sync::Mutex<Vec<u8>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured = std::sync::Arc::new(tokio::sync::Mutex::new(Vec::new()));
        let cap2 = captured.clone();
        let (status, content_type) = (status.to_string(), content_type.to_string());
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut data = Vec::new();
                let mut buf = [0u8; 8192];
                let mut content_len: Option<usize> = None;
                let mut header_end: Option<usize> = None;
                loop {
                    match sock.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            data.extend_from_slice(&buf[..n]);
                            if header_end.is_none() {
                                if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                                    header_end = Some(pos + 4);
                                    let head = String::from_utf8_lossy(&data[..pos]).to_ascii_lowercase();
                                    for line in head.lines() {
                                        if let Some(v) = line.strip_prefix("content-length:") {
                                            content_len = v.trim().parse().ok();
                                        }
                                    }
                                }
                            }
                            if let (Some(he), Some(cl)) = (header_end, content_len) {
                                if data.len() >= he + cl { break; }
                            }
                        }
                    }
                }
                *cap2.lock().await = data;
                let resp = format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            }
        });
        (addr.port(), captured)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::audio::encode_wav;

    #[test]
    fn default_stt_extensions_are_safe() {
        let s = OpenAiCompatStt::new("http://127.0.0.1:1/v1", None, "m").unwrap();
        assert_eq!(s.partial_interval_ms(), 1200);
        assert!(s.preflight().is_ok());
        assert!(!s.is_fatal_error("network error"));
    }

    #[test]
    fn parse_handles_json_text_and_errors() {
        assert_eq!(parse_transcription(r#"{"text":" 放下滚一屏 "}"#).unwrap(), "放下滚一屏");
        assert_eq!(parse_transcription("你好").unwrap(), "你好");
        assert!(parse_transcription(r#"{"error":{"message":"bad key"}}"#).unwrap_err().contains("bad key"));
        assert!(parse_transcription("{broken").is_err());
    }

    #[test]
    fn whisper_server_accepts_only_loopback() {
        assert!(validate_loopback("http://127.0.0.1:8080").is_ok());
        assert!(validate_loopback("http://localhost:9000/").is_ok());
        for bad in ["http://192.168.1.5:8080", "https://api.example.com", "http://127.0.0.1.evil.com", "file:///etc/passwd", "not a url"] {
            assert!(validate_loopback(bad).is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn openai_compat_stt_posts_multipart_and_parses_text() {
        let (port, cap) = test_util::serve_raw("200 OK", "application/json", r#"{"text":"小落，往下滚一屏"}"#).await;
        let stt = OpenAiCompatStt::new(&format!("http://127.0.0.1:{port}/v1"), Some("sk-test-123456789".into()), "FunAudioLLM/SenseVoiceSmall").unwrap();
        let wav = encode_wav(&[0.0f32; 160], 16000);
        let text = stt.transcribe(&wav, 16000, "zh", &["微信".into(), "轻落".into()]).await.unwrap();
        assert_eq!(text, "小落，往下滚一屏");
        let raw = cap.lock().await;
        let s = String::from_utf8_lossy(&raw);
        let head = s.split("\r\n\r\n").next().unwrap_or("");
        assert!(head.starts_with("POST /v1/audio/transcriptions HTTP/1.1"), "{head}");
        assert!(head.to_ascii_lowercase().contains("authorization: bearer sk-test-123456789"));
        assert!(head.to_ascii_lowercase().contains("multipart/form-data"));
        assert!(s.contains("name=\"model\""));
        assert!(s.contains("SenseVoiceSmall"));
        assert!(s.contains("name=\"file\"; filename=\"speech.wav\""));
        assert!(s.contains("轻落"));
    }

    #[tokio::test]
    async fn openai_compat_stt_scrubs_key_from_errors() {
        let (port, _cap) = test_util::serve_raw("401 Unauthorized", "application/json", r#"{"error":{"message":"Incorrect API key sk-secret-abcdef123456"}}"#).await;
        let stt = OpenAiCompatStt::new(&format!("http://127.0.0.1:{port}/v1"), Some("sk-secret-abcdef123456".into()), "m").unwrap();
        let err = stt.transcribe(b"wav", 16000, "zh", &[]).await.unwrap_err();
        assert!(err.contains("401"), "{err}");
        assert!(!err.contains("sk-secret-abcdef123456"), "{err}");
    }

    #[tokio::test]
    async fn whisper_server_posts_to_inference_without_auth() {
        let (port, cap) = test_util::serve_raw("200 OK", "application/json", r#"{"text":"打开微信"}"#).await;
        let stt = WhisperServerStt::new(&format!("http://127.0.0.1:{port}")).unwrap();
        let text = stt.transcribe(b"RIFFfake", 16000, "zh", &[]).await.unwrap();
        assert_eq!(text, "打开微信");
        let raw = cap.lock().await;
        let s = String::from_utf8_lossy(&raw);
        assert!(s.starts_with("POST /inference "), "{}", s.lines().next().unwrap_or(""));
        assert!(!s.to_ascii_lowercase().contains("authorization"));
    }
}
