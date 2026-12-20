//! Local speech model manager (whisper.cpp GGML models from the hf-mirror China mirror).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const HF_MIRROR_API: &str = "https://hf-mirror.com/api/models/ggerganov/whisper.cpp/tree/main";
pub const HF_MIRROR_FILES: &str = "https://hf-mirror.com/ggerganov/whisper.cpp/resolve/main";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechModelPreset {
    pub id: String,
    pub label: String,
    pub filename: String,
    pub url: String,
    pub size_mb: u32,
    pub note: String,
}

pub fn presets() -> Vec<SpeechModelPreset> {
    vec![
        SpeechModelPreset { id: "whisper:base".into(), label: "Whisper Base（轻量）".into(), filename: "ggml-base-q5_1.bin".into(), url: format!("{HF_MIRROR_FILES}/ggml-base-q5_1.bin"), size_mb: 60, note: "约 60 MB，速度最快，适合日常短指令。".into() },
        SpeechModelPreset { id: "whisper:small".into(), label: "Whisper Small（更准）".into(), filename: "ggml-small-q5_1.bin".into(), url: format!("{HF_MIRROR_FILES}/ggml-small-q5_1.bin"), size_mb: 190, note: "约 190 MB，中文识别更准确，占用更多内存。".into() },
    ]
}

pub fn preset(id: &str) -> Option<SpeechModelPreset> { presets().into_iter().find(|p| p.id == id) }

pub fn models_dir(data_dir: &Path) -> PathBuf { data_dir.join("models") }

pub fn model_path(data_dir: &Path, id: &str) -> Option<PathBuf> { preset(id).map(|p| models_dir(data_dir).join(p.filename)) }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechModelStatus {
    pub id: String,
    pub label: String,
    pub filename: String,
    pub url: String,
    pub size_mb: u32,
    pub note: String,
    pub installed: bool,
    pub path: Option<String>,
    pub installed_bytes: Option<u64>,
}

pub fn list(data_dir: &Path) -> Vec<SpeechModelStatus> {
    let dir = models_dir(data_dir);
    presets().into_iter().map(|p| {
        let path = dir.join(&p.filename);
        let meta = std::fs::metadata(&path).ok().filter(|m| m.len() > 1024);
        SpeechModelStatus {
            id: p.id, label: p.label, filename: p.filename, url: p.url, size_mb: p.size_mb, note: p.note,
            installed: meta.is_some(),
            path: meta.as_ref().map(|_| path.to_string_lossy().to_string()),
            installed_bytes: meta.map(|m| m.len()),
        }
    }).collect()
}

pub fn remove(data_dir: &Path, id: &str) -> Result<(), String> {
    let path = model_path(data_dir, id).ok_or_else(|| format!("未知的语音模型：{id}"))?;
    if path.exists() { std::fs::remove_file(&path).map_err(|e| format!("删除模型失败：{e}"))?; }
    let part = path.with_extension("part");
    if part.exists() { let _ = std::fs::remove_file(part); }
    Ok(())
}

fn sha256_file(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 { break; }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

/// Extracts the LFS sha256 for `filename` from hf-mirror's tree API response.
pub fn expected_sha256(tree_json: &str, filename: &str) -> Result<String, String> {
    let v: serde_json::Value = serde_json::from_str(tree_json).map_err(|e| format!("无法解析模型清单：{e}"))?;
    let arr = v.as_array().ok_or_else(|| "模型清单格式不正确".to_string())?;
    for item in arr {
        if item.get("path").and_then(|p| p.as_str()) == Some(filename) {
            if let Some(oid) = item.get("lfs").and_then(|l| l.get("oid")).and_then(|o| o.as_str()) {
                let oid = oid.trim().to_lowercase();
                if oid.len() == 64 && oid.chars().all(|c| c.is_ascii_hexdigit()) { return Ok(oid); }
            }
            return Err(format!("模型清单里没有「{filename}」的 SHA-256 校验值，已停止下载。"));
        }
    }
    Err(format!("模型清单里找不到「{filename}」"))
}

pub async fn fetch_expected_sha256(api_url: &str, filename: &str) -> Result<String, String> {
    let client = crate::providers::build_http_client();
    let resp = client.get(api_url).timeout(std::time::Duration::from_secs(20)).send().await.map_err(|e| format!("获取模型校验信息失败：{e}"))?;
    if !resp.status().is_success() { return Err(format!("获取模型校验信息失败：HTTP {}", resp.status().as_u16())); }
    let text = resp.text().await.map_err(|e| e.to_string())?;
    expected_sha256(&text, filename)
}

/// Downloads to `<file>.part`, verifies SHA-256 against `expected_sha256`, then renames into place.
/// `base_url` is the directory containing the model file (the preset URL without the filename).
pub async fn install_from(base_url: &str, filename: &str, dest_dir: &Path, expected_sha256: &str, progress: impl Fn(u64, Option<u64>) + Send + Sync) -> Result<PathBuf, String> {
    let expected = expected_sha256.trim().to_lowercase();
    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("缺少有效的 SHA-256 校验值，已停止下载。".into());
    }
    std::fs::create_dir_all(dest_dir).map_err(|e| format!("无法创建模型目录：{e}"))?;
    let final_path = dest_dir.join(filename);
    let part_path = dest_dir.join(format!("{filename}.part"));
    let url = format!("{}/{filename}", base_url.trim_end_matches('/'));
    let client = crate::providers::build_http_client();
    let resp = client.get(&url).timeout(std::time::Duration::from_secs(1800)).send().await.map_err(|e| format!("下载模型失败：{e}"))?;
    if !resp.status().is_success() { return Err(format!("下载模型失败：HTTP {}", resp.status().as_u16())); }
    let total = resp.content_length();
    let mut file = std::fs::File::create(&part_path).map_err(|e| format!("无法写入模型文件：{e}"))?;
    {
        use futures_util::StreamExt;
        use std::io::Write;
        let mut stream = resp.bytes_stream();
        let mut downloaded: u64 = 0;
        let mut last_report: u64 = 0;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| { let _ = std::fs::remove_file(&part_path); format!("下载中断：{e}") })?;
            file.write_all(&chunk).map_err(|e| format!("写入模型失败：{e}"))?;
            downloaded += chunk.len() as u64;
            if downloaded - last_report > 512 * 1024 { last_report = downloaded; progress(downloaded, total); }
        }
        progress(downloaded, total);
    }
    drop(file);
    let got = sha256_file(&part_path)?;
    if got != expected {
        let _ = std::fs::remove_file(&part_path);
        return Err(format!("模型校验失败（SHA-256 不匹配），文件可能已损坏，请重试。"));
    }
    std::fs::rename(&part_path, &final_path).map_err(|e| format!("保存模型失败：{e}"))?;
    Ok(final_path)
}

pub async fn install(data_dir: &Path, id: &str, progress: impl Fn(u64, Option<u64>) + Send + Sync) -> Result<PathBuf, String> {
    let p = preset(id).ok_or_else(|| format!("未知的语音模型：{id}"))?;
    let sha = fetch_expected_sha256(HF_MIRROR_API, &p.filename).await?;
    let base = p.url.trim_end_matches(&format!("/{}", p.filename));
    install_from(base, &p.filename, &models_dir(data_dir), &sha, progress).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn presets_lightweight_and_accurate_models_from_hf_mirror() {
        let ps = presets();
        assert_eq!(ps.len(), 2);
        assert!(ps.iter().all(|p| p.url.starts_with("https://hf-mirror.com/")));
        assert!(preset("whisper:base").is_some());
        assert!(preset("whisper:small").is_some());
        assert!(preset("whisper:large").is_none());
    }

    #[test]
    fn expected_sha256_reads_lfs_oid_only() {
        let tree = r#"[{"path":"ggml-base-q5_1.bin","lfs":{"oid":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}},{"path":"README.md"}]"#;
        assert_eq!(expected_sha256(tree, "ggml-base-q5_1.bin").unwrap(), "a".repeat(64));
        assert!(expected_sha256(tree, "README.md").is_err());
        assert!(expected_sha256(tree, "missing.bin").is_err());
        assert!(expected_sha256("{}", "x").is_err());
    }

    async fn serve_bytes(body: Vec<u8>) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut s, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf).await;
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(head.as_bytes()).await;
                let _ = s.write_all(&body).await;
            }
        });
        addr.port()
    }

    #[tokio::test]
    async fn install_verifies_sha256_and_rejects_corruption() {
        let dir = std::env::temp_dir().join(format!("qingluo-models-{}", uuid::Uuid::new_v4()));
        let body: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        let good_sha = hex::encode(Sha256::digest(&body));
        let port = serve_bytes(body.clone()).await;
        let path = install_from(&format!("http://127.0.0.1:{port}"), "ggml-test.bin", &dir, &good_sha, |_, _| {}).await.unwrap();
        assert!(path.exists());
        assert_eq!(std::fs::read(&path).unwrap(), body);
        assert!(!dir.join("ggml-test.bin.part").exists());

        let port2 = serve_bytes(b"corrupted bytes".to_vec()).await;
        let err = install_from(&format!("http://127.0.0.1:{port2}"), "ggml-bad.bin", &dir, &good_sha, |_, _| {}).await.unwrap_err();
        assert!(err.contains("校验失败"), "{err}");
        assert!(!dir.join("ggml-bad.bin").exists());
        assert!(!dir.join("ggml-bad.bin.part").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_and_remove_update_status() {
        let dir = std::env::temp_dir().join(format!("qingluo-models-{}", uuid::Uuid::new_v4()));
        assert!(list(&dir).iter().all(|m| !m.installed));
        std::fs::create_dir_all(models_dir(&dir)).unwrap();
        std::fs::write(models_dir(&dir).join("ggml-base-q5_1.bin"), vec![1u8; 2048]).unwrap();
        let st = list(&dir);
        assert!(st.iter().find(|m| m.id == "whisper:base").unwrap().installed);
        assert!(!st.iter().find(|m| m.id == "whisper:small").unwrap().installed);
        remove(&dir, "whisper:base").unwrap();
        assert!(!list(&dir).iter().any(|m| m.installed));
        assert!(remove(&dir, "nope").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
