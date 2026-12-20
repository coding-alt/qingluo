//! macOS Apple Speech Framework (SFSpeechRecognizer) bridge.

use super::stt::SttEngine;
use std::future::Future;
use std::pin::Pin;

pub fn locale_for_language(language: &str) -> String {
    let l = language.trim().to_ascii_lowercase();
    if l.is_empty() || l == "auto" || l.starts_with("zh") {
        "zh-CN".to_string()
    } else if l.starts_with("en") {
        "en-US".to_string()
    } else if l.contains('-') {
        language.trim().to_string()
    } else {
        match l.as_str() {
            "ja" => "ja-JP".to_string(),
            "ko" => "ko-KR".to_string(),
            "fr" => "fr-FR".to_string(),
            "de" => "de-DE".to_string(),
            "es" => "es-ES".to_string(),
            _ => "zh-CN".to_string(),
        }
    }
}

#[derive(Clone)]
pub struct AppleSpeechStt {
    locale: String,
}

const UNSUPPORTED: &str = "当前系统不支持 macOS 语音识别（Apple Speech）。请到「设置 → 语音」切换为「可配置 API」。";

impl AppleSpeechStt {
    pub fn new(language: &str) -> Result<Self, String> {
        if !cfg!(target_os = "macos") {
            return Err(UNSUPPORTED.to_string());
        }
        Ok(Self { locale: locale_for_language(language) })
    }
}

#[cfg(target_os = "macos")]
mod sys {
    use std::os::raw::{c_char, c_int};

    extern "C" {
        pub fn ql_speech_authorize(timeout_ms: i64, err: *mut *mut c_char) -> c_int;
        pub fn ql_speech_transcribe_file(path: *const c_char, locale: *const c_char, timeout_ms: i64, out_text: *mut *mut c_char, err: *mut *mut c_char) -> c_int;
        pub fn ql_speech_free(ptr: *mut c_char);
    }

    pub fn take(ptr: *mut c_char) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let s = unsafe { std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned() };
        unsafe { ql_speech_free(ptr) };
        s
    }
}

#[cfg(target_os = "macos")]
fn transcribe_blocking(path: &std::path::Path, locale: &str) -> Result<String, String> {
    use std::ffi::CString;
    use std::ptr::null_mut;
    let p = CString::new(path.to_string_lossy().as_bytes()).map_err(|_| "音频路径包含无效字符".to_string())?;
    let l = CString::new(locale).map_err(|_| "语言编码包含无效字符".to_string())?;
    let mut out: *mut std::os::raw::c_char = null_mut();
    let mut err: *mut std::os::raw::c_char = null_mut();
    let rc = unsafe { sys::ql_speech_transcribe_file(p.as_ptr(), l.as_ptr(), 60_000, &mut out, &mut err) };
    let err_msg = sys::take(err);
    if rc == 0 {
        Ok(sys::take(out))
    } else {
        Err(if err_msg.is_empty() { "语音识别失败，请重试。".to_string() } else { err_msg })
    }
}

impl SttEngine for AppleSpeechStt {
    fn id(&self) -> &'static str { "apple" }
    fn label(&self) -> String { "macOS 语音识别".into() }
    fn partial_interval_ms(&self) -> u64 { 2000 }

    fn preflight(&self) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            use std::ptr::null_mut;
            let mut err: *mut std::os::raw::c_char = null_mut();
            let rc = unsafe { sys::ql_speech_authorize(120_000, &mut err) };
            if rc == 0 {
                Ok(())
            } else {
                let msg = sys::take(err);
                Err(if msg.is_empty() { "语音识别授权失败。".to_string() } else { msg })
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            Err(UNSUPPORTED.to_string())
        }
    }

    fn is_fatal_error(&self, msg: &str) -> bool {
        msg.contains("授权") || msg.contains("不支持") || msg.contains("权限") || msg.contains("被拒绝")
    }

    fn transcribe<'a>(&'a self, wav: &'a [u8], _sample_rate: u32, _language: &'a str, _hotwords: &'a [String]) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
        Box::pin(async move {
            #[cfg(not(target_os = "macos"))]
            {
                let _ = wav;
                return Err(UNSUPPORTED.to_string());
            }
            #[cfg(target_os = "macos")]
            {
                let path = std::env::temp_dir().join(format!("qingluo-stt-{}.wav", uuid::Uuid::new_v4()));
                std::fs::write(&path, wav).map_err(|e| format!("写入临时音频失败：{e}"))?;
                let locale = self.locale.clone();
                let p2 = path.clone();
                let res = tokio::task::spawn_blocking(move || transcribe_blocking(&p2, &locale)).await;
                let _ = std::fs::remove_file(&path);
                match res {
                    Ok(r) => r,
                    Err(e) => Err(format!("语音识别任务异常：{e}")),
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_for_language_maps_chinese_and_english() {
        assert_eq!(locale_for_language("zh"), "zh-CN");
        assert_eq!(locale_for_language("auto"), "zh-CN");
        assert_eq!(locale_for_language(""), "zh-CN");
        assert_eq!(locale_for_language("en"), "en-US");
        assert_eq!(locale_for_language("ja-JP"), "ja-JP");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn apple_stt_reports_expected_identity_and_fatal_errors() {
        let s = AppleSpeechStt::new("zh").unwrap();
        assert_eq!(s.id(), "apple");
        assert_eq!(s.partial_interval_ms(), 2000);
        assert!(s.is_fatal_error("语音识别权限被拒绝"));
        assert!(!s.is_fatal_error("语音识别服务暂不可用，请检查网络"));
        assert!(!s.is_fatal_error("网络超时"));
    }
}
