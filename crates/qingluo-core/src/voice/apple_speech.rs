//! macOS Apple Speech Framework (SFSpeechRecognizer) bridge.

use super::stt::{LiveSttStream, SttEngine};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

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

    use std::ffi::c_void;

    pub type StreamCb = extern "C" fn(*mut c_void, *const c_char, c_int, *const c_char);

    extern "C" {
        pub fn ql_speech_authorize(timeout_ms: i64, err: *mut *mut c_char) -> c_int;
        pub fn ql_speech_transcribe_file(path: *const c_char, locale: *const c_char, timeout_ms: i64, out_text: *mut *mut c_char, err: *mut *mut c_char) -> c_int;
        pub fn ql_speech_free(ptr: *mut c_char);
        pub fn ql_speech_stream_create(locale: *const c_char, cb: StreamCb, ctx: *mut c_void, err: *mut *mut c_char) -> *mut c_void;
        pub fn ql_speech_stream_append(handle: *mut c_void, samples: *const f32, frames: c_int);
        pub fn ql_speech_stream_finish(handle: *mut c_void);
        pub fn ql_speech_stream_destroy(handle: *mut c_void);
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

#[derive(Default)]
struct StreamState {
    partial: String,
    final_text: Option<String>,
    error: Option<String>,
    done: bool,
}

struct StreamShared {
    state: Mutex<StreamState>,
    cond: Condvar,
}

impl StreamShared {
    fn new() -> Self {
        Self { state: Mutex::new(StreamState::default()), cond: Condvar::new() }
    }

    fn wait_final(&self, timeout: Duration) -> Result<String, String> {
        let deadline = Instant::now() + timeout;
        let mut st = self.state.lock().unwrap();
        loop {
            if let Some(err) = st.error.clone() {
                return Err(err);
            }
            if let Some(text) = st.final_text.clone() {
                return Ok(text);
            }
            let now = Instant::now();
            if now >= deadline {
                if !st.partial.trim().is_empty() {
                    return Ok(st.partial.clone());
                }
                return Err("语音识别超时，请重试。".into());
            }
            let (guard, _) = self.cond.wait_timeout(st, deadline - now).unwrap();
            st = guard;
        }
    }
}

#[cfg(target_os = "macos")]
extern "C" fn stream_callback(ctx: *mut std::ffi::c_void, text: *const std::os::raw::c_char, is_final: std::os::raw::c_int, err: *const std::os::raw::c_char) {
    if ctx.is_null() {
        return;
    }
    let shared = unsafe { &*(ctx as *const StreamShared) };
    let mut st = shared.state.lock().unwrap();
    if !err.is_null() {
        let msg = unsafe { std::ffi::CStr::from_ptr(err) }.to_string_lossy().into_owned();
        if st.final_text.is_none() {
            st.error = Some(msg);
        }
        st.done = true;
        shared.cond.notify_all();
        return;
    }
    let text = if text.is_null() {
        String::new()
    } else {
        unsafe { std::ffi::CStr::from_ptr(text) }.to_string_lossy().into_owned()
    };
    if is_final != 0 {
        st.final_text = Some(text);
        st.done = true;
    } else if !text.is_empty() {
        st.partial = text;
    }
    shared.cond.notify_all();
}

struct AppleLiveStream {
    #[cfg(target_os = "macos")]
    handle: Option<*mut std::ffi::c_void>,
    shared: Arc<StreamShared>,
}

unsafe impl Send for AppleLiveStream {}

impl Drop for AppleLiveStream {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(h) = self.handle.take() {
            unsafe { sys::ql_speech_stream_destroy(h) };
        }
    }
}

impl LiveSttStream for AppleLiveStream {
    fn append(&self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        #[cfg(target_os = "macos")]
        if let Some(h) = self.handle {
            unsafe { sys::ql_speech_stream_append(h, samples.as_ptr(), samples.len().min(i32::MAX as usize) as i32) };
        }
    }

    fn partial(&self) -> String {
        self.shared.state.lock().unwrap().partial.clone()
    }

    fn is_done(&self) -> bool {
        self.shared.state.lock().unwrap().done
    }

    fn finish(self: Box<Self>) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send>> {
        Box::pin(async move {
            #[cfg(target_os = "macos")]
            if let Some(h) = self.handle {
                unsafe { sys::ql_speech_stream_finish(h) };
            }
            let shared = self.shared.clone();
            let res = tokio::task::spawn_blocking(move || shared.wait_final(Duration::from_millis(3000))).await;
            match res {
                Ok(r) => r,
                Err(e) => Err(format!("语音识别任务异常：{e}")),
            }
        })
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

    fn start_live_stream(&self, _language: &str, _hotwords: &[String]) -> Option<Box<dyn LiveSttStream>> {
        #[cfg(target_os = "macos")]
        {
            use std::ffi::CString;
            use std::ptr::null_mut;
            let locale = CString::new(self.locale.as_str()).ok()?;
            let shared = Arc::new(StreamShared::new());
            let ctx = Arc::as_ptr(&shared) as *mut std::ffi::c_void;
            let mut err: *mut std::os::raw::c_char = null_mut();
            let handle = unsafe { sys::ql_speech_stream_create(locale.as_ptr(), stream_callback, ctx, &mut err) };
            if handle.is_null() {
                let msg = sys::take(err);
                if !msg.is_empty() {
                    eprintln!("轻落：流式语音识别启动失败：{msg}");
                }
                return None;
            }
            Some(Box::new(AppleLiveStream { handle: Some(handle), shared }))
        }
        #[cfg(not(target_os = "macos"))]
        {
            None
        }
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
