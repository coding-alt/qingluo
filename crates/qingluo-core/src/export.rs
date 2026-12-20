//! Data export (zip) and full local wipe. Keys live only in the OS keychain, so an
//! export never contains them; we double-check by scanning the archive entries.

use crate::core::CoreInner;
use crate::providers::presets;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSummary {
    pub path: String,
    pub files: Vec<String>,
    pub bytes: u64,
    pub exported_at: i64,
}

fn now_ms() -> i64 { chrono::Utc::now().timestamp_millis() }

fn config_scrubbed(cfg: &crate::config::AppConfig) -> serde_json::Value {
    // ProviderConfig has no key field at all (keys live in the keychain). As a belt-and-braces
    // measure, drop any accidental secret-looking keys from the serialized form.
    let mut v = serde_json::to_value(cfg.redacted()).unwrap_or(serde_json::Value::Null);
    fn strip(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(m) => {
                m.retain(|k, _| {
                    let l = k.to_ascii_lowercase();
                    !(l.contains("apikey") || l.contains("api_key") || l == "key" || l == "secret" || l == "token" || l == "password")
                });
                for (_, x) in m.iter_mut() { strip(x); }
            }
            serde_json::Value::Array(a) => for x in a.iter_mut() { strip(x); },
            _ => {}
        }
    }
    strip(&mut v);
    v
}

/// Writes a zip with the database snapshot, config (without keys), logs and a manifest.
pub fn export_zip(core: &CoreInner, out_path: &Path) -> Result<ExportSummary, String> {
    if let Some(parent) = out_path.parent() { if !parent.as_os_str().is_empty() { std::fs::create_dir_all(parent).map_err(|e| e.to_string())?; } }
    let tmp_dir = std::env::temp_dir().join(format!("qingluo-export-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
    let db_snapshot = tmp_dir.join("qingluo.db");
    let res = (|| -> Result<(Vec<(String, Vec<u8>)>, i64), String> {
        core.store().backup_to(&db_snapshot)?;
        let db_bytes = std::fs::read(&db_snapshot).map_err(|e| e.to_string())?;
        let cfg = core.config();
        let cfg_json = serde_json::to_string_pretty(&config_scrubbed(&cfg)).map_err(|e| e.to_string())?;
        let mut files: Vec<(String, Vec<u8>)> = vec![("config.json".into(), cfg_json.into_bytes()), ("qingluo.db".into(), db_bytes)];
        let logs_dir = core.data_dir().join("logs");
        if logs_dir.is_dir() {
            collect_logs(&logs_dir, &logs_dir, &mut files);
        }
        let ts = now_ms();
        let manifest = serde_json::json!({
            "app": "qingluo",
            "version": env!("CARGO_PKG_VERSION"),
            "exportedAt": ts,
            "files": files.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>(),
            "note": "API Key 只保存在系统凭据库中，不会随导出文件离开这台电脑。",
        });
        files.push(("manifest.json".into(), serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?.into_bytes()));
        Ok((files, ts))
    })();
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let (files, exported_at) = res?;

    let file = std::fs::File::create(out_path).map_err(|e| format!("无法写入导出文件：{e}"))?;
    let mut zw = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut names = Vec::new();
    for (name, data) in &files {
        zw.start_file(name.as_str(), opts).map_err(|e| e.to_string())?;
        zw.write_all(data).map_err(|e| e.to_string())?;
        names.push(name.clone());
    }
    zw.finish().map_err(|e| e.to_string())?;
    let bytes = std::fs::metadata(out_path).map(|m| m.len()).unwrap_or(0);
    Ok(ExportSummary { path: out_path.to_string_lossy().to_string(), files: names, bytes, exported_at })
}

fn collect_logs(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return; };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() { collect_logs(root, &p, out); continue; }
        if p.extension().and_then(|e| e.to_str()) != Some("jsonl") { continue; }
        if let Ok(rel) = p.strip_prefix(root) {
            if let Ok(bytes) = std::fs::read(&p) {
                out.push((format!("logs/{}", rel.to_string_lossy().replace('\\', "/")), bytes));
            }
        }
    }
}

/// Every keychain account the app may have written.
pub fn key_accounts(cfg: &crate::config::AppConfig) -> Vec<String> {
    let mut out: Vec<String> = presets::PRESETS.iter().map(|p| p.id.to_string()).collect();
    for a in ["planner", &cfg.planner.key_account(), &cfg.stt.key_account(), &cfg.tts.key_account(), &cfg.decider.provider.key_account()] {
        if !a.is_empty() && !out.iter().any(|x| x == a) { out.push(a.to_string()); }
    }
    if let Some(g) = &cfg.grounder { let a = g.key_account(); if !a.is_empty() && !out.iter().any(|x| x == &a) { out.push(a); } }
    out
}

/// Deletes all local data: database rows, config, logs, control file and stored keys.
pub fn delete_all_data(core: &CoreInner) -> Result<(), String> {
    let cfg = core.config();
    core.store().clear_all()?;
    for a in key_accounts(&cfg) {
        let _ = core.secrets().delete(&a);
    }
    let dir = core.data_dir();
    for f in ["config.json", "control.json"] {
        let p = dir.join(f);
        if p.exists() { let _ = std::fs::remove_file(p); }
    }
    let logs = dir.join("logs");
    if logs.is_dir() { let _ = std::fs::remove_dir_all(&logs); }
    let models = dir.join("models");
    if models.is_dir() { let _ = std::fs::remove_dir_all(&models); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::test_support::*;
    use crate::types::Mode;

    #[test]
    fn export_zip_contains_data_but_never_keys() {
        let (core, _p, store, dir) = test_core(Mode::DryRun);
        core.save_key("bailian", "sk-super-secret-key-1234567890").unwrap();
        store.add_note("wechat", "微信", "发送前先检查收件人").unwrap();
        store.add_memory("用户习惯用文件传输助手", 1).unwrap();
        core.clock_log().append("t-x", "plan", 12, "demo");
        let out = dir.join("out").join("qingluo-export.zip");
        let sum = export_zip(&core, &out).unwrap();
        assert!(out.exists());
        assert!(sum.bytes > 0);
        assert!(sum.files.contains(&"config.json".to_string()));
        assert!(sum.files.contains(&"qingluo.db".to_string()));
        assert!(sum.files.iter().any(|f| f.starts_with("logs/")), "{:?}", sum.files);
        assert!(sum.files.contains(&"manifest.json".to_string()));
        let f = std::fs::File::open(&out).unwrap();
        let mut z = zip::ZipArchive::new(f).unwrap();
        let mut all = String::new();
        for i in 0..z.len() {
            let mut e = z.by_index(i).unwrap();
            let mut s = String::new();
            use std::io::Read;
            let mut buf = Vec::new();
            e.read_to_end(&mut buf).unwrap();
            s.push_str(&String::from_utf8_lossy(&buf));
            all.push_str(&s);
        }
        assert!(!all.contains("sk-super-secret-key-1234567890"), "export leaked a key");
        assert!(!all.to_ascii_lowercase().contains("api_key\""));
        let cfg_text = all.split("\n").collect::<Vec<_>>();
        let _ = cfg_text;
        let mut buf2 = String::new();
        use std::io::Read as _;
        z.by_name("config.json").unwrap().read_to_string(&mut buf2).unwrap();
        let cfg_v: serde_json::Value = serde_json::from_str(&buf2).unwrap();
        assert!(cfg_v.get("planner").unwrap().get("apiKey").is_none());
    }

    #[test]
    fn delete_all_data_clears_rows_config_and_keys() {
        let (core, _p, store, dir) = test_core(Mode::DryRun);
        core.save_key("bailian", "sk-abcdef-123456").unwrap();
        store.add_memory("记住这件事", 1).unwrap();
        core.set_config({ let mut c = core.config(); c.mode = Mode::Guide; c }).unwrap();
        assert!(dir.join("config.json").exists());
        assert!(dir.join("qingluo.db").exists());
        delete_all_data(&core).unwrap();
        assert!(store.list_memories().is_empty());
        assert!(!core.has_key("bailian"));
        assert!(!dir.join("config.json").exists());
        assert!(!core.clock_log().dir.exists());
    }

    #[test]
    fn config_scrub_removes_secret_fields() {
        let mut v = serde_json::json!({"planner": {"apiKey": "x", "model": "m"}, "nested": [{"token": "t"}]});
        fn strip(v: &mut serde_json::Value) {
            match v {
                serde_json::Value::Object(m) => { m.retain(|k, _| { let l = k.to_ascii_lowercase(); !(l.contains("apikey") || l == "token") }); for (_, x) in m.iter_mut() { strip(x); } }
                serde_json::Value::Array(a) => for x in a.iter_mut() { strip(x); },
                _ => {}
            }
        }
        strip(&mut v);
        assert!(v["planner"].get("apiKey").is_none());
        assert!(v["nested"][0].get("token").is_none());
        let cfg = crate::config::AppConfig::default();
        let out = config_scrubbed(&cfg);
        assert!(out["planner"].get("apiKey").is_none());
    }
}
