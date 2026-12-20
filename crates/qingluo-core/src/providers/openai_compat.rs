use super::presets::{guess_vision, ModelInfo};
use super::{build_http_client, ProviderError};
use crate::config::ApiProtocol;
use crate::redact::scrub;
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug, Clone, Default)]
pub struct ChatRequest {
    pub model: String,
    pub system: Option<String>,
    pub user_text: String,
    /// Raw base64 JPEG strings or full data URLs.
    pub images: Vec<String>,
    pub max_tokens: u32,
    pub temperature: f32,
    pub json_mode: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StreamEvent {
    Delta(String),
    Done,
}

#[derive(Clone)]
pub struct OpenAiCompat {
    base_url: String,
    api_key: Option<String>,
    extra_headers: BTreeMap<String, String>,
    protocol: ApiProtocol,
    http: reqwest::Client,
    secrets: Vec<String>,
}

impl std::fmt::Debug for OpenAiCompat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenAiCompat").field("base_url", &self.base_url).field("has_key", &self.api_key.is_some()).field("protocol", &self.protocol).finish()
    }
}

fn content_to_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts.iter().filter_map(|p| p.get("text").and_then(|t| t.as_str()).or_else(|| p.as_str())).collect::<Vec<_>>().join(""),
        _ => String::new(),
    }
}

fn split_image(img: &str) -> (String, String) {
    if let Some(rest) = img.strip_prefix("data:") {
        if let Some((meta, data)) = rest.split_once(',') {
            let media = meta.split(';').next().unwrap_or("image/jpeg").to_string();
            return (media, data.to_string());
        }
    }
    ("image/jpeg".to_string(), img.to_string())
}

fn data_url(img: &str) -> String {
    if img.starts_with("data:") { img.to_string() } else { format!("data:image/jpeg;base64,{img}") }
}

fn extract_output_text(proto: ApiProtocol, v: &Value) -> String {
    match proto {
        ApiProtocol::OpenaiResponses => {
            if let Some(t) = v.get("output_text").and_then(|x| x.as_str()) { return t.to_string(); }
            let mut out = String::new();
            if let Some(items) = v.get("output").and_then(|x| x.as_array()) {
                for item in items {
                    if let Some(content) = item.get("content").and_then(|x| x.as_array()) {
                        for c in content {
                            if let Some(t) = c.get("text").and_then(|x| x.as_str()) { out.push_str(t); }
                        }
                    }
                }
            }
            out
        }
        ApiProtocol::Anthropic => v.get("content").and_then(|c| c.as_array())
            .map(|arr| arr.iter().filter_map(|b| b.get("text").and_then(|t| t.as_str())).collect::<Vec<_>>().join(""))
            .unwrap_or_default(),
        _ => v.get("choices").and_then(|c| c.get(0)).and_then(|c| c.get("message")).and_then(|m| m.get("content")).map(content_to_text).unwrap_or_default(),
    }
}

fn is_chat_model(id: &str) -> bool {
    let m = id.to_ascii_lowercase();
    const NON_CHAT: &[&str] = &[
        "embedding", "embed-", "rerank", "whisper", "tts", "asr", "audio", "realtime", "transcribe",
        "moderation", "dall-e", "sora", "stable-diffusion", "flux", "image-gen", "video-gen", "text-to-speech",
        "speech-to-text", "omni-moderation", "voice",
    ];
    !NON_CHAT.iter().any(|t| m.contains(t))
}

impl OpenAiCompat {
    pub fn new(base_url: &str, api_key: Option<String>, extra_headers: BTreeMap<String, String>) -> Self {
        Self::with_protocol(base_url, api_key, extra_headers, ApiProtocol::Auto)
    }

    pub fn with_protocol(base_url: &str, api_key: Option<String>, extra_headers: BTreeMap<String, String>, protocol: ApiProtocol) -> Self {
        let key = api_key.filter(|k| !k.trim().is_empty());
        let secrets = key.iter().cloned().collect();
        Self {
            base_url: base_url.trim().trim_end_matches('/').to_string(),
            api_key: key,
            extra_headers,
            protocol,
            http: build_http_client(),
            secrets,
        }
    }

    pub fn base_url(&self) -> &str { &self.base_url }
    pub fn has_key(&self) -> bool { self.api_key.is_some() }
    fn proto(&self) -> ApiProtocol { self.protocol.effective(&self.base_url) }

    fn scrub(&self, s: &str) -> String { scrub(s, &self.secrets) }

    fn endpoint(&self, path: &str) -> String {
        if path.starts_with("http://") || path.starts_with("https://") { path.to_string() }
        else { format!("{}/{}", self.base_url, path.trim_start_matches('/')) }
    }

    fn request(&self, method: reqwest::Method, url: &str) -> reqwest::RequestBuilder {
        let mut rb = self.http.request(method, url);
        match self.proto() {
            ApiProtocol::Anthropic => {
                if let Some(k) = &self.api_key { rb = rb.header("x-api-key", k); }
                rb = rb.header("anthropic-version", "2023-06-01");
            }
            _ => {
                if let Some(k) = &self.api_key { rb = rb.bearer_auth(k); }
            }
        }
        for (k, v) in &self.extra_headers { rb = rb.header(k.as_str(), v.as_str()); }
        rb
    }

    fn map_status(&self, status: reqwest::StatusCode, body: &str) -> ProviderError {
        let detail = self.scrub(body.trim());
        let detail: String = detail.chars().take(300).collect();
        let msg = match status.as_u16() {
            400 => format!("请求参数有误（HTTP 400），请检查模型名是否可用。{detail}"),
            401 => "API Key 无效或已失效（HTTP 401），请重新复制。".to_string(),
            402 => format!("账户余额不足（HTTP 402）。{detail}"),
            403 => format!("没有权限访问该模型（HTTP 403），请确认已开通。{detail}"),
            404 => "接口地址或模型名不正确（HTTP 404）。".to_string(),
            429 => "请求过于频繁或额度不足（HTTP 429）。".to_string(),
            s if s >= 500 => format!("服务商暂时不可用（HTTP {s}）。"),
            s => format!("服务商返回错误（HTTP {s}）：{detail}"),
        };
        ProviderError::new(msg)
    }

    fn ensure_base(&self) -> Result<(), ProviderError> {
        if self.base_url.is_empty() {
            return Err(ProviderError::new("还没有填写接口地址（Base URL）。请在「设置 → 模型」里补全。"));
        }
        if !(self.base_url.starts_with("http://") || self.base_url.starts_with("https://")) {
            return Err(ProviderError::new("接口地址需要以 http:// 或 https:// 开头。"));
        }
        Ok(())
    }

    fn chat_body(&self, req: &ChatRequest, stream: bool) -> Value {
        fn host_of(url: &str) -> String {
            let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
            let authority = rest.split('/').next().unwrap_or("");
            let host = if authority.starts_with('[') {
                authority.split(']').next().map(|h| format!("{h}]")).unwrap_or_default()
            } else {
                authority.split(':').next().unwrap_or("").to_string()
            };
            host.to_ascii_lowercase()
        }
        let user_content: Value = if req.images.is_empty() {
            Value::String(req.user_text.clone())
        } else {
            let mut parts = vec![json!({"type": "text", "text": req.user_text})];
            for img in &req.images {
                parts.push(json!({"type": "image_url", "image_url": {"url": data_url(img)}}));
            }
            Value::Array(parts)
        };
        let mut messages = Vec::new();
        if let Some(sys) = &req.system { if !sys.is_empty() { messages.push(json!({"role": "system", "content": sys})); } }
        messages.push(json!({"role": "user", "content": user_content}));
        let mut body = json!({
            "model": req.model,
            "stream": stream,
            "max_tokens": if req.max_tokens == 0 { 700 } else { req.max_tokens },
            "messages": messages,
        });
        if req.temperature > 0.0 { body["temperature"] = json!(req.temperature); }
        if req.json_mode { body["response_format"] = json!({"type": "json_object"}); }
        // Hidden reasoning adds seconds of TTFT on thinking-by-default models; desktop actions need the first token fast.
        let host = host_of(&self.base_url);
        if host.contains("volces.com") || host.contains("volcengine") || host.contains("byteplus") || host.contains("modelark") {
            body["thinking"] = json!({"type": "disabled"});
        } else if host == "127.0.0.1" || host == "localhost" || host == "::1" || host == "[::1]" {
            body["chat_template_kwargs"] = json!({"enable_thinking": false});
        } else if host.contains("dashscope") && req.model.to_ascii_lowercase().contains("qwen3") {
            body["enable_thinking"] = json!(false);
        }
        body
    }

    fn responses_body(&self, req: &ChatRequest, stream: bool) -> Value {
        let mut content = vec![json!({"type": "input_text", "text": req.user_text})];
        for img in &req.images {
            content.push(json!({"type": "input_image", "image_url": data_url(img)}));
        }
        let mut body = json!({
            "model": req.model,
            "input": [{"role": "user", "content": content}],
            "max_output_tokens": if req.max_tokens == 0 { 700 } else { req.max_tokens },
        });
        if stream { body["stream"] = json!(true); }
        if let Some(sys) = &req.system { if !sys.is_empty() { body["instructions"] = json!(sys); } }
        if req.temperature > 0.0 { body["temperature"] = json!(req.temperature); }
        if req.json_mode { body["text"] = json!({"format": {"type": "json_object"}}); }
        body
    }

    fn anthropic_body(&self, req: &ChatRequest, stream: bool) -> Value {
        let mut content = vec![json!({"type": "text", "text": req.user_text})];
        for img in &req.images {
            let (media, data) = split_image(img);
            content.push(json!({"type": "image", "source": {"type": "base64", "media_type": media, "data": data}}));
        }
        let mut body = json!({
            "model": req.model,
            "max_tokens": if req.max_tokens == 0 { 700 } else { req.max_tokens },
            "messages": [{"role": "user", "content": content}],
            "stream": stream,
        });
        if let Some(sys) = &req.system { if !sys.is_empty() { body["system"] = json!(sys); } }
        if req.temperature > 0.0 { body["temperature"] = json!(req.temperature); }
        body
    }

    fn body(&self, req: &ChatRequest, stream: bool) -> Value {
        match self.proto() {
            ApiProtocol::OpenaiResponses => self.responses_body(req, stream),
            ApiProtocol::Anthropic => self.anthropic_body(req, stream),
            _ => self.chat_body(req, stream),
        }
    }

    /// Stream a chat completion, sending text deltas to `tx`, then `StreamEvent::Done`.
    pub async fn stream_chat(&self, req: &ChatRequest, tx: UnboundedSender<StreamEvent>) -> Result<(), ProviderError> {
        self.ensure_base()?;
        let proto = self.proto();
        let path = match proto {
            ApiProtocol::OpenaiResponses => "responses",
            ApiProtocol::Anthropic => "messages",
            _ => "chat/completions",
        };
        let url = self.endpoint(path);
        let resp = self.request(reqwest::Method::POST, &url)
            .header("Accept", "text/event-stream")
            .json(&self.body(req, true))
            .send()
            .await
            .map_err(|e| ProviderError::new(format!("无法连接模型服务：{}", self.scrub(&e.to_string()))))?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(self.map_status(status, &text));
        }
        let mut stream = resp.bytes_stream();
        let mut buf = String::new();
        let mut done = false;
        let mut got_any = false;
        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|e| ProviderError::new(format!("模型服务连接中断：{}", self.scrub(&e.to_string()))))?;
            buf.push_str(&String::from_utf8_lossy(&bytes));
            while let Some(pos) = buf.find('\n') {
                let line = buf[..pos].trim_end_matches('\r').to_string();
                buf.drain(..=pos);
                let line = line.trim();
                if line.is_empty() || line.starts_with(':') || line.starts_with("event:") { continue; }
                let data = if let Some(d) = line.strip_prefix("data:") { d.trim() } else { continue; };
                if data == "[DONE]" { done = true; break; }
                let v: Value = match serde_json::from_str(data) {
                    Ok(v) => v,
                    Err(_) => continue,
                };
                if let Some(err) = v.get("error") {
                    let msg = err.get("message").and_then(|m| m.as_str()).unwrap_or("模型服务返回了错误").to_string();
                    return Err(ProviderError::new(format!("模型服务错误：{}", self.scrub(&msg))));
                }
                match proto {
                    ApiProtocol::OpenaiResponses => {
                        let ty = v.get("type").and_then(|x| x.as_str()).unwrap_or("");
                        if ty == "response.output_text.delta" {
                            if let Some(text) = v.get("delta").and_then(|x| x.as_str()) {
                                if !text.is_empty() { got_any = true; let _ = tx.send(StreamEvent::Delta(text.to_string())); }
                            }
                        } else if ty == "response.failed" {
                            let msg = v.pointer("/response/error/message").and_then(|x| x.as_str()).unwrap_or("模型服务返回了错误").to_string();
                            return Err(ProviderError::new(format!("模型服务错误：{}", self.scrub(&msg))));
                        } else if ty == "response.completed" || ty == "response.incomplete" {
                            done = true;
                        }
                    }
                    ApiProtocol::Anthropic => {
                        let ty = v.get("type").and_then(|x| x.as_str()).unwrap_or("");
                        if ty == "content_block_delta" {
                            if let Some(text) = v.pointer("/delta/text").and_then(|x| x.as_str()) {
                                if !text.is_empty() { got_any = true; let _ = tx.send(StreamEvent::Delta(text.to_string())); }
                            }
                        } else if ty == "error" {
                            let msg = v.pointer("/error/message").and_then(|x| x.as_str()).unwrap_or("模型服务返回了错误").to_string();
                            return Err(ProviderError::new(format!("模型服务错误：{}", self.scrub(&msg))));
                        } else if ty == "message_stop" {
                            done = true;
                        }
                    }
                    _ => {
                        if let Some(text) = v.get("choices").and_then(|c| c.get(0)).and_then(|c| c.get("delta")).and_then(|d| d.get("content")).map(content_to_text) {
                            if !text.is_empty() { got_any = true; let _ = tx.send(StreamEvent::Delta(text)); }
                        }
                    }
                }
            }
            if done { break; }
        }
        // Some compatible servers return a plain JSON body instead of SSE.
        if !got_any && !done {
            if let Ok(v) = serde_json::from_str::<Value>(buf.trim()) {
                let text = extract_output_text(proto, &v);
                if !text.is_empty() { got_any = true; let _ = tx.send(StreamEvent::Delta(text)); }
            }
        }
        if !got_any {
            return Err(ProviderError::new("模型没有返回任何内容，请检查模型名或稍后重试。"));
        }
        let _ = tx.send(StreamEvent::Done);
        Ok(())
    }

    /// Non-streaming completion, used for connection tests and JSON decisions.
    pub async fn complete(&self, req: &ChatRequest) -> Result<String, ProviderError> {
        self.ensure_base()?;
        let proto = self.proto();
        let path = match proto {
            ApiProtocol::OpenaiResponses => "responses",
            ApiProtocol::Anthropic => "messages",
            _ => "chat/completions",
        };
        let url = self.endpoint(path);
        let fut = self.request(reqwest::Method::POST, &url).json(&self.body(req, false)).send();
        let resp = tokio::time::timeout(std::time::Duration::from_secs(45), fut).await
            .map_err(|_| ProviderError::new("模型服务响应超时，请检查网络或换一个更快的模型。"))?
            .map_err(|e| ProviderError::new(format!("无法连接模型服务：{}", self.scrub(&e.to_string()))))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() { return Err(self.map_status(status, &text)); }
        let v: Value = serde_json::from_str(&text).map_err(|_| ProviderError::new("模型服务返回了无法解析的内容。"))?;
        let content = extract_output_text(proto, &v);
        if content.trim().is_empty() {
            return Err(ProviderError::new("模型返回了空内容。"));
        }
        Ok(content.trim().to_string())
    }

    pub async fn list_models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        self.ensure_base()?;
        let proto = self.proto();
        let mut url = self.endpoint("models");
        if proto == ApiProtocol::Anthropic && !url.contains('?') { url.push_str("?limit=1000"); }
        let resp = tokio::time::timeout(std::time::Duration::from_secs(15), self.request(reqwest::Method::GET, &url).send()).await
            .map_err(|_| ProviderError::new("获取模型列表超时。"))?
            .map_err(|e| ProviderError::new(format!("无法连接模型服务：{}", self.scrub(&e.to_string()))))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() { return Err(self.map_status(status, &text)); }
        let v: Value = serde_json::from_str(&text).map_err(|_| ProviderError::new("模型列表格式无法解析。"))?;
        let arr = v.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default();
        let mut out = Vec::new();
        for item in arr {
            let id = item.get("id").and_then(|i| i.as_str()).unwrap_or("").to_string();
            if id.is_empty() || !is_chat_model(&id) { continue; }
            let domain = item.get("domain").and_then(|x| x.as_str()).unwrap_or("");
            let domain_l = domain.to_ascii_lowercase();
            if domain_l.contains("generation") || domain_l.contains("embedding") || domain_l.contains("rerank") { continue; }
            if let Some(api) = item.get("api_supported").and_then(|x| x.as_object()) {
                let chat = ["chat/completions", "responses", "messages"].iter().any(|k| api.get(*k).and_then(|v| v.as_bool()).unwrap_or(false));
                if !chat { continue; }
            }
            let label = item.get("display_name").or_else(|| item.get("name")).and_then(|x| x.as_str()).filter(|s| !s.is_empty()).unwrap_or(&id).to_string();
            let vision = if let Some(mods) = item.pointer("/modalities/input_modalities").and_then(|x| x.as_array()) {
                mods.iter().any(|m| m.as_str().map(|s| s.eq_ignore_ascii_case("image")).unwrap_or(false))
            } else if !domain.is_empty() {
                domain_l.contains("vlm") || domain_l.contains("vision") || domain_l.contains("multimodal")
            } else {
                guess_vision(&id)
            };
            out.push(ModelInfo { label, id, vision });
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out.dedup_by(|a, b| a.id == b.id);
        Ok(out)
    }

    pub async fn test(&self, model: &str) -> Result<String, ProviderError> {
        let req = ChatRequest { model: model.to_string(), system: None, user_text: "请只回复两个字：可用".into(), images: vec![], max_tokens: 16, temperature: 0.0, json_mode: false };
        let out = self.complete(&req).await?;
        Ok(out.chars().take(40).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::mpsc::unbounded_channel;

    async fn serve_once(status: &str, content_type: &str, body: &str) -> (String, std::sync::Arc<std::sync::Mutex<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let resp = format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
        let captured = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let cap2 = captured.clone();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut data = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    if n == 0 { break; }
                    data.extend_from_slice(&buf[..n]);
                    if let Some(header_end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&data[..header_end]).to_ascii_lowercase();
                        let content_len = headers.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
                        if data.len() >= header_end + 4 + content_len { break; }
                    }
                }
                *cap2.lock().unwrap() = String::from_utf8_lossy(&data).to_string();
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.flush().await;
                let _ = sock.shutdown().await;
            }
        });
        (format!("http://{addr}/v1"), captured)
    }

    #[tokio::test]
    async fn streams_sse_deltas_and_done_across_chunks() {
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"move 100 \"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"200\\n\"}}]}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
        let (base, _rx) = serve_once("200 OK", "text/event-stream", body).await;
        let c = OpenAiCompat::new(&base, Some("sk-test-1234567890".into()), BTreeMap::new());
        let (tx, mut rx) = unbounded_channel();
        let req = ChatRequest { model: "m".into(), user_text: "hi".into(), ..Default::default() };
        c.stream_chat(&req, tx).await.unwrap();
        let mut out = String::new();
        let mut done = false;
        while let Some(ev) = rx.recv().await {
            match ev { StreamEvent::Delta(d) => out.push_str(&d), StreamEvent::Done => { done = true; break; } }
        }
        assert_eq!(out, "move 100 200\n");
        assert!(done);
    }

    #[tokio::test]
    async fn responses_protocol_streams_and_completes() {
        let body = "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"he\"}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"llo\"}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"output\":[]}}\n\n";
        let (base, rx) = serve_once("200 OK", "text/event-stream", body).await;
        let c = OpenAiCompat::with_protocol(&base, Some("sk-test".into()), BTreeMap::new(), ApiProtocol::OpenaiResponses);
        let (tx, mut rxev) = unbounded_channel();
        let req = ChatRequest { model: "gpt-4.1".into(), system: Some("sys".into()), user_text: "hi".into(), images: vec!["QUJD".into()], ..Default::default() };
        c.stream_chat(&req, tx).await.unwrap();
        let mut out = String::new();
        while let Some(ev) = rxev.recv().await {
            match ev { StreamEvent::Delta(d) => out.push_str(&d), StreamEvent::Done => break }
        }
        assert_eq!(out, "hello");
        let sent = rx.lock().unwrap().clone();
        assert!(sent.starts_with("POST /v1/responses "), "{}", sent.lines().next().unwrap_or(""));
        assert!(sent.contains("\"instructions\":\"sys\""));
        assert!(sent.contains("\"type\":\"input_image\""));
    }

    #[tokio::test]
    async fn anthropic_protocol_uses_messages_headers_stream_and_plain_completion() {
        let body = "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"你好\"}}\n\ndata: {\"type\":\"message_stop\"}\n\n";
        let (base, rx) = serve_once("200 OK", "text/event-stream", body).await;
        let c = OpenAiCompat::with_protocol(&base, Some("sk-ant-test".into()), BTreeMap::new(), ApiProtocol::Anthropic);
        let (tx, mut rxev) = unbounded_channel();
        let req = ChatRequest { model: "claude-sonnet-4-5".into(), system: Some("sys".into()), user_text: "hi".into(), images: vec!["data:image/png;base64,QUJD".into()], ..Default::default() };
        c.stream_chat(&req, tx).await.unwrap();
        let mut out = String::new();
        while let Some(ev) = rxev.recv().await {
            match ev { StreamEvent::Delta(d) => out.push_str(&d), StreamEvent::Done => break }
        }
        assert_eq!(out, "你好");
        let sent = rx.lock().unwrap().clone();
        assert!(sent.starts_with("POST /v1/messages "), "{}", sent.lines().next().unwrap_or(""));
        assert!(sent.to_ascii_lowercase().contains("x-api-key: sk-ant-test"));
        assert!(sent.to_ascii_lowercase().contains("anthropic-version: 2023-06-01"));
        assert!(sent.contains("\"type\":\"image\""));
        let body = "{\"content\":[{\"type\":\"text\",\"text\":\"ok\"}]}";
        let (base2, _rx2) = serve_once("200 OK", "application/json", body).await;
        let c2 = OpenAiCompat::with_protocol(&base2, None, BTreeMap::new(), ApiProtocol::Anthropic);
        assert_eq!(c2.complete(&ChatRequest { model: "m".into(), user_text: "x".into(), ..Default::default() }).await.unwrap(), "ok");
    }

    #[tokio::test]
    async fn maps_http_errors_and_scrubs_key() {
        let body = "{\"error\":{\"message\":\"Incorrect API key provided: sk-secret-abcdef123456\"}}";
        let (base, _rx) = serve_once("401 Unauthorized", "application/json", body).await;
        let c = OpenAiCompat::new(&base, Some("sk-secret-abcdef123456".into()), BTreeMap::new());
        let err = c.test("m").await.unwrap_err();
        assert!(err.0.contains("401"));
        assert!(!err.0.contains("sk-secret-abcdef123456"));
    }

    #[tokio::test]
    async fn json_decision_completion_and_test() {
        let body = "{\"choices\":[{\"message\":{\"content\":\"{\\\"risky\\\": false}\"}}]}";
        let (base, _rx) = serve_once("200 OK", "application/json", body).await;
        let c = OpenAiCompat::new(&base, None, BTreeMap::new());
        let out = c.complete(&ChatRequest { model: "m".into(), user_text: "x".into(), json_mode: true, ..Default::default() }).await.unwrap();
        assert_eq!(out, "{\"risky\": false}");
    }

    #[tokio::test]
    async fn list_models_parses_ids_and_guesses_vision() {
        let body = "{\"data\":[{\"id\":\"qwen3-vl-plus\"},{\"id\":\"deepseek-chat\"},{\"id\":\"qwen3-vl-plus\"},{\"id\":\"text-embedding-3-large\"}]}";
        let (base, _rx) = serve_once("200 OK", "application/json", body).await;
        let c = OpenAiCompat::new(&base, None, BTreeMap::new());
        let models = c.list_models().await.unwrap();
        assert_eq!(models.len(), 2);
        assert!(models.iter().find(|m| m.id == "qwen3-vl-plus").unwrap().vision);
        assert!(!models.iter().find(|m| m.id == "deepseek-chat").unwrap().vision);
    }

    #[test]
    fn protocol_auto_detects_anthropic_hosts() {
        assert_eq!(ApiProtocol::Auto.effective("https://api.anthropic.com/v1"), ApiProtocol::Anthropic);
        assert_eq!(ApiProtocol::Auto.effective("https://api.openai.com/v1"), ApiProtocol::OpenaiChat);
        assert_eq!(ApiProtocol::OpenaiResponses.effective("https://api.anthropic.com/v1"), ApiProtocol::OpenaiResponses);
    }

    #[test]
    fn missing_base_url_is_rejected_with_actionable_message() {
        let c = OpenAiCompat::new("", None, BTreeMap::new());
        let err = c.ensure_base().unwrap_err();
        assert!(err.0.contains("Base URL"));
    }

    #[test]
    fn body_disables_hidden_thinking_for_ark_and_local_endpoints() {
        let req = ChatRequest { model: "ep-x".into(), user_text: "hi".into(), ..Default::default() };
        let ark = OpenAiCompat::new("https://ark.cn-beijing.volces.com/api/v3", None, BTreeMap::new());
        assert_eq!(ark.body(&req, true)["thinking"]["type"], "disabled");
        assert_eq!(ark.body(&req, false)["thinking"]["type"], "disabled");
        let local = OpenAiCompat::new("http://127.0.0.1:8000/v1", None, BTreeMap::new());
        assert_eq!(local.body(&req, true)["chat_template_kwargs"]["enable_thinking"], false);
        let generic = OpenAiCompat::new("https://api.example.com/v1", None, BTreeMap::new());
        let gb = generic.body(&req, true);
        assert!(gb.get("thinking").is_none());
        assert!(gb.get("chat_template_kwargs").is_none());
        let qwen = ChatRequest { model: "qwen3-max".into(), user_text: "hi".into(), ..Default::default() };
        let ds = OpenAiCompat::new("https://dashscope.aliyuncs.com/compatible-mode/v1", None, BTreeMap::new());
        assert_eq!(ds.body(&qwen, true)["enable_thinking"], false);
        let qwen_non_thinking_host = OpenAiCompat::new("https://api.example.com/v1", None, BTreeMap::new());
        assert!(qwen_non_thinking_host.body(&qwen, true).get("enable_thinking").is_none());
    }

    #[test]
    fn body_sends_images_only_when_present() {
        let c = OpenAiCompat::new("http://x/v1", None, BTreeMap::new());
        let b = c.body(&ChatRequest { model: "m".into(), user_text: "看屏幕".into(), ..Default::default() }, true);
        assert!(b["messages"][0]["content"].is_string());
        let b2 = c.body(&ChatRequest { model: "m".into(), user_text: "看屏幕".into(), images: vec!["QUJD".into()], ..Default::default() }, true);
        assert_eq!(b2["messages"][0]["content"][1]["type"], "image_url");
        assert_eq!(b2["messages"][0]["content"][1]["image_url"]["url"], "data:image/jpeg;base64,QUJD");
    }
}
