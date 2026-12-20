//! Offline-friendly update manifest check. Nothing is downloaded or executed here:
//! we only parse a signed-optional manifest and tell the UI whether a newer version exists.

use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateManifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub urls: Vec<String>,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub signature: Option<String>,
    #[serde(default)]
    pub pub_date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    pub available: bool,
    pub current: String,
    pub latest: String,
    pub notes: String,
    pub url: Option<String>,
    pub sha256: Option<String>,
}

pub fn parse_manifest(text: &str) -> Result<UpdateManifest, String> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("更新清单不是有效的 JSON：{e}"))?;
    let version = v.get("version").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    if !valid_version(&version) { return Err("更新清单缺少有效的版本号（version）".into()); }
    let notes = v.get("notes").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let mut urls: Vec<String> = v.get("urls").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|u| u.as_str()).map(|s| s.to_string()).collect()).unwrap_or_default();
    if let Some(u) = v.get("url").and_then(|x| x.as_str()) { urls.insert(0, u.to_string()); }
    urls.retain(|u| u.starts_with("https://"));
    let sha256 = v.get("sha256").and_then(|x| x.as_str()).map(|s| s.trim().to_lowercase()).filter(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()));
    let signature = v.get("signature").and_then(|x| x.as_str()).map(|s| s.to_string());
    let pub_date = v.get("pubDate").or_else(|| v.get("pub_date")).and_then(|x| x.as_str()).map(|s| s.to_string());
    Ok(UpdateManifest { version, notes, urls, sha256, signature, pub_date })
}

fn valid_version(v: &str) -> bool {
    let core = v.trim_start_matches('v').split(['-', '+']).next().unwrap_or("");
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() >= 2 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

fn parts(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches('v').split(['-', '+']).next().unwrap_or("").split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect()
}

/// True when `latest` is strictly newer than `current` (semver-style numeric compare).
pub fn is_newer(current: &str, latest: &str) -> bool {
    let (a, b) = (parts(current), parts(latest));
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if y != x { return y > x; }
    }
    false
}

pub fn evaluate(current: &str, manifest: &str) -> Result<UpdateCheck, String> {
    let m = parse_manifest(manifest)?;
    Ok(UpdateCheck {
        available: is_newer(current, &m.version),
        current: current.to_string(),
        latest: m.version,
        notes: m.notes,
        url: m.urls.into_iter().next(),
        sha256: m.sha256,
    })
}

/// Fetches the configured manifest. The update URL must be https (plain http only for localhost tests).
pub async fn check(url: &str, current: &str) -> Result<UpdateCheck, String> {
    let url = url.trim();
    if url.is_empty() { return Err("还没有配置更新地址。".into()); }
    let allowed = url.starts_with("https://") || url.starts_with("http://127.0.0.1") || url.starts_with("http://localhost");
    if !allowed { return Err("更新地址必须以 https:// 开头。".into()); }
    let client = crate::providers::build_http_client();
    let resp = client.get(url).timeout(std::time::Duration::from_secs(10)).send().await.map_err(|e| format!("检查更新失败：{e}"))?;
    if !resp.status().is_success() { return Err(format!("检查更新失败：服务器返回 {}", resp.status().as_u16())); }
    let text = resp.text().await.map_err(|e| format!("读取更新清单失败：{e}"))?;
    evaluate(current, &text)
}

pub fn manifest_template(version: &str, notes: &str, url: &str, sha256: &str) -> String {
    serde_json::to_string_pretty(&json!({"version": version, "notes": notes, "urls": [url], "sha256": sha256})).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn parses_manifest_and_validates_fields() {
        let m = parse_manifest(r#"{"version":"0.2.0","notes":"修复若干问题","urls":["https://example.com/a.dmg","http://insecure/x"],"sha256":"AABB"}"#).unwrap();
        assert_eq!(m.version, "0.2.0");
        assert_eq!(m.urls, vec!["https://example.com/a.dmg".to_string()]);
        assert!(m.sha256.is_none());
        assert!(parse_manifest("{}").is_err());
        assert!(parse_manifest("not json").is_err());
        let good = "a".repeat(64);
        let m2 = parse_manifest(&format!(r#"{{"version":"1.0.0","sha256":"{}"}}"#, good)).unwrap();
        assert_eq!(m2.sha256.as_deref(), Some(good.as_str()));
    }

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.1.0", "0.2.0"));
        assert!(is_newer("0.1.9", "0.1.10"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.3.0", "0.2.9"));
        assert!(is_newer("0.1.0", "1.0"));
    }

    #[test]
    fn evaluate_reports_availability() {
        let c = evaluate("0.1.0", r#"{"version":"0.1.1","notes":"新版本","url":"https://dl.example.com/q.dmg"}"#).unwrap();
        assert!(c.available);
        assert_eq!(c.latest, "0.1.1");
        assert_eq!(c.url.as_deref(), Some("https://dl.example.com/q.dmg"));
        assert!(!evaluate("0.1.1", r#"{"version":"0.1.1"}"#).unwrap().available);
    }

    #[tokio::test]
    async fn check_fetches_and_rejects_insecure_urls() {
        assert!(check("http://example.com/u.json", "0.1.0").await.is_err());
        assert!(check("", "0.1.0").await.is_err());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf).await;
            let body = r#"{"version":"9.9.9","notes":"big"}"#;
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            let _ = s.write_all(resp.as_bytes()).await;
        });
        let c = check(&format!("http://127.0.0.1:{}/u.json", addr.port()), "0.1.0").await.unwrap();
        assert!(c.available);
        assert_eq!(c.latest, "9.9.9");
    }
}
