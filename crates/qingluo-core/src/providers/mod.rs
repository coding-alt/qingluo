pub mod demo;
pub mod openai_compat;
pub mod presets;

pub use openai_compat::{ChatRequest, OpenAiCompat, StreamEvent};
pub use presets::*;

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug, Clone, thiserror::Error)]
#[error("{0}")]
pub struct ProviderError(pub String);

impl ProviderError {
    pub fn new(msg: impl Into<String>) -> Self { ProviderError(msg.into()) }
}

/// Volcengine Ark / Doubao Seed vision models ground targets on a normalized 0-1000 grid.
pub fn norm1000_endpoint(base_url: &str) -> bool {
    let rest = base_url.split_once("://").map(|(_, r)| r).unwrap_or(base_url);
    let authority = rest.split('/').next().unwrap_or("");
    let host = if authority.starts_with('[') {
        authority.split(']').next().map(|h| format!("{h}]")).unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or("").to_string()
    }.to_ascii_lowercase();
    host.contains("volces.com") || host.contains("volcengine") || host.contains("byteplus") || host.contains("modelark")
}

pub fn build_http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(12))
        .user_agent("Qingluo/0.1 (desktop assistant)")
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

/// Anything that can stream a planning reply or return a one-shot JSON completion.
pub trait ChatBackend: Send + Sync {
    fn stream_chat<'a>(&'a self, req: ChatRequest, tx: UnboundedSender<StreamEvent>) -> Pin<Box<dyn Future<Output = Result<(), ProviderError>> + Send + 'a>>;
    fn complete<'a>(&'a self, req: ChatRequest) -> Pin<Box<dyn Future<Output = Result<String, ProviderError>> + Send + 'a>>;
    fn name(&self) -> String;
}

impl ChatBackend for OpenAiCompat {
    fn stream_chat<'a>(&'a self, req: ChatRequest, tx: UnboundedSender<StreamEvent>) -> Pin<Box<dyn Future<Output = Result<(), ProviderError>> + Send + 'a>> {
        Box::pin(async move { OpenAiCompat::stream_chat(self, &req, tx).await })
    }
    fn complete<'a>(&'a self, req: ChatRequest) -> Pin<Box<dyn Future<Output = Result<String, ProviderError>> + Send + 'a>> {
        Box::pin(async move { OpenAiCompat::complete(self, &req).await })
    }
    fn name(&self) -> String { format!("{} ({})", self.base_url(), "OpenAI 兼容") }
}

#[cfg(test)]
mod tests {
    use super::norm1000_endpoint;

    #[test]
    fn norm1000_detects_ark_hosts_only() {
        assert!(norm1000_endpoint("https://ark.cn-beijing.volces.com/api/v3"));
        assert!(norm1000_endpoint("https://ark.cn-shanghai.volcengine.com/api/v3"));
        assert!(!norm1000_endpoint("https://dashscope.aliyuncs.com/compatible-mode/v1"));
        assert!(!norm1000_endpoint("https://api.openai.com/v1"));
        assert!(!norm1000_endpoint(""));
    }
}
