//! Safe wrapper around the macOS AVAudioEngine bridge (AEC capture + in-engine playback).

use std::sync::Arc;
use std::time::Duration;
#[cfg(target_os = "macos")]
use std::ffi::c_void;

#[cfg(target_os = "macos")]
mod sys {
    use std::ffi::c_void;
    use std::os::raw::{c_char, c_double, c_int};

    pub type ChunkCb = extern "C" fn(*const f32, c_int, *mut c_void);

    extern "C" {
        pub fn ql_audio_native_start(cb: ChunkCb, ctx: *mut c_void, use_aec: c_int, out_aec: *mut c_int, err: *mut *mut c_char) -> i32;
        pub fn ql_audio_native_stop();
        pub fn ql_audio_native_is_running() -> c_int;
        pub fn ql_audio_native_aec_active() -> c_int;
        pub fn ql_audio_native_play(samples: *const f32, frames: c_int, sample_rate: c_double) -> i64;
        pub fn ql_audio_native_play_finished(token: i64) -> c_int;
        pub fn ql_audio_native_stop_playback();
        pub fn ql_audio_native_free(p: *mut c_char);
    }

    pub fn take_string(ptr: *mut c_char) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let s = unsafe { std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned() };
        unsafe { ql_audio_native_free(ptr) };
        s
    }

    pub unsafe fn start_raw(cb: ChunkCb, ctx: *mut c_void, use_aec: bool) -> Result<bool, String> {
        let mut out_aec: c_int = 0;
        let mut err: *mut c_char = std::ptr::null_mut();
        let rc = ql_audio_native_start(cb, ctx, if use_aec { 1 } else { 0 }, &mut out_aec, &mut err);
        if rc == 0 {
            Ok(out_aec != 0)
        } else {
            let msg = take_string(err);
            Err(if msg.is_empty() { "麦克风启动失败。".into() } else { msg })
        }
    }
}

/// Returns true when the macOS native audio engine is currently running.
pub fn native_running() -> bool {
    #[cfg(target_os = "macos")]
    {
        unsafe { sys::ql_audio_native_is_running() != 0 }
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Returns true when hardware echo cancellation is active on the capture stream.
pub fn native_aec_active() -> bool {
    #[cfg(target_os = "macos")]
    {
        unsafe { sys::ql_audio_native_aec_active() != 0 }
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Plays mono float samples through the native engine's output bus (part of the AEC loop).
/// Samples must be 48 kHz mono. Returns false when the native engine is unavailable.
pub fn play_mono_blocking(samples: &[f32], should_stop: &dyn Fn() -> bool) -> bool {
    #[cfg(target_os = "macos")]
    {
        if samples.is_empty() || !native_running() {
            return false;
        }
        let token = unsafe { sys::ql_audio_native_play(samples.as_ptr(), samples.len().min(i32::MAX as usize) as i32, 48000.0) };
        if token <= 0 {
            return false;
        }
        loop {
            if should_stop() {
                unsafe { sys::ql_audio_native_stop_playback() };
                return true;
            }
            let state = unsafe { sys::ql_audio_native_play_finished(token) };
            if state != 0 {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (samples, should_stop);
        false
    }
}

pub fn stop_playback() {
    #[cfg(target_os = "macos")]
    {
        unsafe { sys::ql_audio_native_stop_playback() };
    }
}

struct ChunkContext {
    callback: Box<dyn Fn(&[f32]) + Send + Sync + 'static>,
}

#[cfg(target_os = "macos")]
extern "C" fn audio_chunk_trampoline(samples: *const f32, frames: std::os::raw::c_int, ctx: *mut c_void) {
    if samples.is_null() || frames <= 0 || ctx.is_null() {
        return;
    }
    let context = unsafe { &*(ctx as *const ChunkContext) };
    let slice = unsafe { std::slice::from_raw_parts(samples, frames as usize) };
    (context.callback)(slice);
}

/// Starts native microphone capture. The `stop` closure stops the engine synchronously.
/// The callback context is intentionally kept alive for the lifetime of the process: a
/// final audio callback can race with engine teardown, and the allocation is tiny.
pub fn start_capture(on_chunk: Box<dyn Fn(&[f32]) + Send + Sync + 'static>, use_aec: bool) -> Result<(Arc<dyn Fn() + Send + Sync>, bool), String> {
    #[cfg(target_os = "macos")]
    {
        let context = Box::new(ChunkContext { callback: on_chunk });
        let ctx = Box::into_raw(context) as *mut c_void;
        let aec = unsafe { sys::start_raw(audio_chunk_trampoline, ctx, use_aec)? };
        let _ = ctx;
        let stop: Arc<dyn Fn() + Send + Sync> = Arc::new(|| unsafe { sys::ql_audio_native_stop() });
        Ok((stop, aec))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (on_chunk, use_aec);
        Err("当前系统不支持原生音频引擎。".into())
    }
}

#[allow(dead_code)]
pub fn stop_capture() {
    #[cfg(target_os = "macos")]
    {
        unsafe { sys::ql_audio_native_stop() };
    }
}
