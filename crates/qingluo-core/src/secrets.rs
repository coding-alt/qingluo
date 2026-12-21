use std::collections::HashMap;
use std::sync::Mutex;

pub trait SecretStore: Send + Sync {
    fn get(&self, account: &str) -> Option<String>;
    fn set(&self, account: &str, secret: &str) -> Result<(), String>;
    fn delete(&self, account: &str) -> Result<(), String>;
}

/// macOS Keychain / Windows Credential Manager via the `keyring` crate.
///
/// macOS note: API keys are owned by a tiny separately signed helper
/// (`qingluo-keychain-helper`) installed in Application Support. Keychain
/// partition lists bind items to the creating process's cdhash (locally signed
/// apps have no Team ID), so items created directly by the app would require
/// re-authorization after every rebuild. The helper is installed once and never
/// replaced as long as the app itself is rebuilt, so its identity — and the
/// keychain ACL — stays valid across rebuilds. Secrets are exchanged over
/// stdin/stdout, never argv or environment.
///
/// Items written by older app versions (`key:v2:<acct>` / `key:<acct>`) are
/// migrated to `key:v4:<acct>` (owned by the helper) on first read.
pub struct KeyringStore {
    service: String,
    cache: Mutex<HashMap<String, Option<String>>>,
}

#[cfg(target_os = "macos")]
const HELPER_VERSION: &str = env!("QINGLUO_KEYCHAIN_HELPER_VERSION");
#[cfg(target_os = "macos")]
const HELPER_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/qingluo-keychain-helper"));

impl KeyringStore {
    pub fn new(service: &str) -> Self { Self { service: service.to_string(), cache: Mutex::new(HashMap::new()) } }

    #[cfg(not(target_os = "macos"))]
    fn entry(&self, account: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(&self.service, &format!("key:{account}")).map_err(|e| format!("无法访问系统凭据库：{e}"))
    }

    #[cfg(target_os = "macos")]
    fn helper_path() -> std::path::PathBuf {
        if let Some(p) = std::env::var_os("QINGLUO_KEYCHAIN_HELPER") {
            if !p.is_empty() { return std::path::PathBuf::from(p); }
        }
        let base = dirs::data_dir()
            .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Library").join("Application Support")))
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        base.join("com.qingluo.desktop").join("bin").join("qingluo-keychain-helper")
    }

    #[cfg(target_os = "macos")]
    fn helper_version(path: &std::path::Path) -> Option<String> {
        let out = std::process::Command::new(path)
            .arg("version")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        if !out.status.success() { return None; }
        let v = String::from_utf8(out.stdout).ok()?.trim().to_string();
        if v.is_empty() { None } else { Some(v) }
    }

    #[cfg(target_os = "macos")]
    fn ensure_helper() -> Result<std::path::PathBuf, String> {
        use std::io::Write;
        static INSTALLED: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
        if let Some(p) = INSTALLED.get() { return Ok(p.clone()); }
        let path = Self::helper_path();
        // Reuse an already-installed helper when its source version matches.
        // Do not replace it just because the app was rebuilt: its keychain
        // partition identity (cdhash) must stay stable.
        if path.is_file() && Self::helper_version(&path).as_deref() == Some(HELPER_VERSION) {
            let _ = INSTALLED.set(path.clone());
            return Ok(path);
        }
        let parent = path.parent().ok_or_else(|| "钥匙串助手路径无效".to_string())?;
        std::fs::create_dir_all(parent).map_err(|e| format!("无法创建钥匙串助手目录：{e}"))?;
        let tmp = parent.join(format!("qingluo-keychain-helper.tmp.{}", std::process::id()));
        let mut f = std::fs::File::create(&tmp).map_err(|e| format!("无法写入钥匙串助手：{e}"))?;
        f.write_all(HELPER_BYTES).map_err(|e| format!("无法写入钥匙串助手：{e}"))?;
        drop(f);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| format!("无法设置钥匙串助手权限：{e}"))?;
        }
        std::fs::rename(&tmp, &path).map_err(|e| format!("无法安装钥匙串助手：{e}"))?;
        if Self::helper_version(&path).as_deref() != Some(HELPER_VERSION) {
            return Err("钥匙串助手安装校验失败".into());
        }
        let _ = INSTALLED.set(path.clone());
        Ok(path)
    }

    /// Runs the stable helper: `get` returns stdout (None if no item), `set`
    /// receives the secret over stdin, `delete` removes the item.
    #[cfg(target_os = "macos")]
    fn run_helper(&self, op: &str, account: &str, input: Option<&str>) -> Result<Option<String>, String> {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let path = Self::ensure_helper()?;
        let key_account = format!("key:v4:{account}");
        let mut child = Command::new(&path)
            .arg(op).arg(&self.service).arg(&key_account)
            .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("无法启动钥匙串助手：{e}"))?;
        if let Some(secret) = input {
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(secret.as_bytes()).map_err(|e| format!("无法写入系统凭据库：{e}"))?;
            }
        }
        let out = child.wait_with_output().map_err(|e| format!("钥匙串助手异常退出：{e}"))?;
        if op == "get" {
            if out.status.code() == Some(44) { return Ok(None); }
            if !out.status.success() { return Err("无法读取系统凭据库".into()); }
            let s = String::from_utf8(out.stdout).map_err(|_| "系统凭据不是有效文本".to_string())?;
            return Ok(if s.is_empty() { None } else { Some(s) });
        }
        if !out.status.success() { return Err("无法写入或删除系统凭据库".into()); }
        Ok(None)
    }

    #[cfg(target_os = "macos")]
    fn legacy_get(&self, key_name: &str) -> Option<String> {
        let entry = keyring::Entry::new(&self.service, key_name).ok()?;
        entry.get_password().ok().filter(|s| !s.is_empty())
    }
}

#[cfg(target_os = "macos")]
impl SecretStore for KeyringStore {
    fn get(&self, account: &str) -> Option<String> {
        if let Some(hit) = self.cache.lock().unwrap().get(account) { return hit.clone(); }
        let mut value = match self.run_helper("get", account, None) {
            Ok(Some(secret)) => Some(secret),
            _ => None,
        };
        if value.is_none() {
            // One-time migration for keys created by older builds.
            for legacy in [format!("key:v2:{account}"), format!("key:{account}")] {
                if let Some(secret) = self.legacy_get(&legacy) {
                    let _ = self.run_helper("set", account, Some(&secret));
                    value = Some(secret);
                    break;
                }
            }
        }
        self.cache.lock().unwrap().insert(account.to_string(), value.clone());
        value
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        self.run_helper("set", account, Some(secret)).map(|_| ())?;
        self.cache.lock().unwrap().insert(account.to_string(), Some(secret.to_string()));
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        let result = self.run_helper("delete", account, None).map(|_| ());
        // Best-effort cleanup of pre-helper items.
        for legacy in [format!("key:v2:{account}"), format!("key:{account}")] {
            if let Ok(entry) = keyring::Entry::new(&self.service, &legacy) {
                let _ = entry.delete_credential();
            }
        }
        if result.is_ok() {
            self.cache.lock().unwrap().insert(account.to_string(), None);
        }
        result
    }
}

#[cfg(not(target_os = "macos"))]
impl SecretStore for KeyringStore {
    fn get(&self, account: &str) -> Option<String> {
        self.entry(account).ok()?.get_password().ok().filter(|s| !s.is_empty())
    }
    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        self.entry(account)?.set_password(secret).map_err(|e| format!("无法写入系统凭据库：{e}"))
    }
    fn delete(&self, account: &str) -> Result<(), String> {
        match self.entry(account)?.delete_credential() {
            Ok(()) => Ok(()),
            Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(format!("无法删除凭据：{e}")),
        }
    }
}

#[derive(Default)]
pub struct MemoryStore {
    map: Mutex<HashMap<String, String>>,
}

impl MemoryStore {
    pub fn new() -> Self { Self::default() }
}

impl SecretStore for MemoryStore {
    fn get(&self, account: &str) -> Option<String> { self.map.lock().unwrap().get(&account.to_ascii_lowercase()).cloned() }
    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        self.map.lock().unwrap().insert(account.to_ascii_lowercase(), secret.to_string());
        Ok(())
    }
    fn delete(&self, account: &str) -> Result<(), String> {
        self.map.lock().unwrap().remove(&account.to_ascii_lowercase());
        Ok(())
    }
}

pub fn env_key_name(account: &str) -> String {
    format!("QINGLUO_{}_API_KEY", account.to_ascii_uppercase().replace(['-', '.', ' '], "_"))
}

/// Environment variables override the keychain so the CLI and developers can inject keys.
pub fn resolve_secret(store: &dyn SecretStore, account: &str) -> Option<String> {
    let env_name = env_key_name(account);
    if let Ok(v) = std::env::var(&env_name) {
        let v = v.trim().to_string();
        if !v.is_empty() { return Some(v); }
    }
    store.get(account)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_roundtrip_is_case_insensitive_on_account() {
        let s = MemoryStore::new();
        assert!(s.get("bailian").is_none());
        s.set("Bailian", "sk-test-123456").unwrap();
        assert_eq!(s.get("bailian").as_deref(), Some("sk-test-123456"));
        s.delete("bailian").unwrap();
        assert!(s.get("bailian").is_none());
    }

    #[test]
    fn env_override_wins_over_store() {
        let s = MemoryStore::new();
        s.set("qingluo-test-env", "from-store").unwrap();
        std::env::set_var("QINGLUO_QINGLUO_TEST_ENV_API_KEY", "from-env");
        assert_eq!(env_key_name("qingluo-test-env"), "QINGLUO_QINGLUO_TEST_ENV_API_KEY");
        assert_eq!(resolve_secret(&s, "qingluo-test-env").as_deref(), Some("from-env"));
        std::env::remove_var("QINGLUO_QINGLUO_TEST_ENV_API_KEY");
        assert_eq!(resolve_secret(&s, "qingluo-test-env").as_deref(), Some("from-store"));
    }
}
