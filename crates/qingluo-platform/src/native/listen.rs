//! Global keyboard/mouse listener.
//!
//! macOS uses its own listen-only `CGEventTap` on a dedicated thread. We deliberately do not use `rdev`
//! here: its key handler calls `TISCopyCurrentKeyboardInputSource`/`TSMGetInputSourceProperty` lazily on
//! the event-tap thread, which since macOS 26 traps with `dispatch_assert_queue_fail` (the Text Input
//! Source API is main-queue only). The listener only needs to know "a key was pressed" and whether it
//! was Escape, so it never touches the keyboard layout. Windows keeps using `rdev`.
use crate::types::UserInput;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

static LAST_ESC_MS: AtomicI64 = AtomicI64::new(0);

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Tracks Escape presses and reports true when two arrive within one second.
struct DoubleEsc {
    last_ms: AtomicI64,
}

impl DoubleEsc {
    const fn new() -> Self {
        Self { last_ms: AtomicI64::new(0) }
    }

    fn press(&self, at_ms: i64) -> bool {
        let prev = self.last_ms.swap(at_ms, Ordering::SeqCst);
        if prev != 0 && at_ms >= prev && at_ms - prev <= 1000 {
            // Consume the pair so a third quick press starts a new sequence.
            self.last_ms.store(0, Ordering::SeqCst);
            true
        } else {
            false
        }
    }
}

static DOUBLE_ESC: DoubleEsc = DoubleEsc::new();

/// Shared dispatch for one user input event. `kind` is one of `key`, `mouse`, `pointer_move`, `wheel`.
fn dispatch(state: &ListenerState, kind: &str, at_ms: i64) {
    let agent = super::common::agent_action_recent();
    if !agent {
        (state.on_input)(UserInput { kind: kind.into(), at_ms, agent: false });
    }
}

pub struct ListenerState {
    on_input: Arc<dyn Fn(UserInput) + Send + Sync>,
    on_escape_twice: Arc<dyn Fn() + Send + Sync>,
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use core_foundation_sys::base::*;
    use core_foundation_sys::mach_port::*;
    use core_foundation_sys::runloop::*;
    use std::ffi::c_void;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    const TAP_HID: u32 = 0; // kCGHIDEventTap
    const HEAD_INSERT: u32 = 0; // kCGHeadInsertEventTap
    const LISTEN_ONLY: u32 = 1; // kCGEventTapOptionListenOnly

    const EV_LEFT_MOUSE_DOWN: u32 = 1;
    const EV_RIGHT_MOUSE_DOWN: u32 = 3;
    const EV_MOUSE_MOVED: u32 = 5;
    const EV_LEFT_MOUSE_DRAGGED: u32 = 6;
    const EV_RIGHT_MOUSE_DRAGGED: u32 = 7;
    const EV_KEY_DOWN: u32 = 10;
    const EV_SCROLL_WHEEL: u32 = 22;
    const EV_OTHER_MOUSE_DOWN: u32 = 25;
    const EV_OTHER_MOUSE_DRAGGED: u32 = 27;

    const FIELD_KEYBOARD_KEYCODE: u32 = 9; // kCGKeyboardEventKeycode
    const KEYCODE_ESCAPE: i64 = 53;

    const MASK: u64 = (1 << EV_LEFT_MOUSE_DOWN)
        | (1 << EV_RIGHT_MOUSE_DOWN)
        | (1 << EV_MOUSE_MOVED)
        | (1 << EV_LEFT_MOUSE_DRAGGED)
        | (1 << EV_RIGHT_MOUSE_DRAGGED)
        | (1 << EV_KEY_DOWN)
        | (1 << EV_SCROLL_WHEEL)
        | (1 << EV_OTHER_MOUSE_DOWN)
        | (1 << EV_OTHER_MOUSE_DRAGGED);

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventTapCreate(
            tap: u32,
            place: u32,
            options: u32,
            events_of_interest: u64,
            callback: extern "C" fn(*mut c_void, u32, *mut c_void, *mut c_void) -> *mut c_void,
            user_info: *mut c_void,
        ) -> *mut c_void;
        fn CGEventTapEnable(tap: *mut c_void, enable: bool);
        fn CGEventGetIntegerValueField(event: *mut c_void, field: u32) -> i64;
    }

    extern "C" fn tap_callback(_proxy: *mut c_void, kind: u32, event: *mut c_void, user_info: *mut c_void) -> *mut c_void {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            if user_info.is_null() || event.is_null() {
                return;
            }
            // SAFETY: `user_info` points at the `ListenerState` boxed in `start` and kept alive for the
            // lifetime of the run loop thread. The callback runs on that single thread.
            let state = unsafe { &*(user_info as *const ListenerState) };
            let at = now_ms();
            match kind {
                EV_KEY_DOWN => {
                    let keycode = unsafe { CGEventGetIntegerValueField(event, FIELD_KEYBOARD_KEYCODE) };
                    if keycode == KEYCODE_ESCAPE && !super::super::common::agent_action_recent() && DOUBLE_ESC.press(at) {
                        (state.on_escape_twice)();
                    }
                    dispatch(state, "key", at);
                }
                EV_LEFT_MOUSE_DOWN | EV_RIGHT_MOUSE_DOWN | EV_OTHER_MOUSE_DOWN => dispatch(state, "mouse", at),
                EV_MOUSE_MOVED | EV_LEFT_MOUSE_DRAGGED | EV_RIGHT_MOUSE_DRAGGED | EV_OTHER_MOUSE_DRAGGED => dispatch(state, "pointer_move", at),
                EV_SCROLL_WHEEL => dispatch(state, "wheel", at),
                _ => {}
            }
        }));
        // Listen-only taps must return the original event untouched.
        event
    }

    pub fn run(state: ListenerState) {
        let raw = Box::into_raw(Box::new(state));
        let tap = unsafe { CGEventTapCreate(TAP_HID, HEAD_INSERT, LISTEN_ONLY, MASK, tap_callback, raw as *mut c_void) };
        if tap.is_null() {
            eprintln!("全局输入监听启动失败（可能缺少辅助功能/输入监听权限）");
            unsafe { drop(Box::from_raw(raw)); }
            return;
        }
        unsafe {
            let source = CFMachPortCreateRunLoopSource(std::ptr::null(), tap as CFMachPortRef, 0);
            if source.is_null() {
                eprintln!("全局输入监听启动失败：无法创建事件监听源");
                CFRelease(tap);
                drop(Box::from_raw(raw));
                return;
            }
            let rl = CFRunLoopGetCurrent();
            CFRunLoopAddSource(rl, source, kCFRunLoopCommonModes);
            CGEventTapEnable(tap, true);
            CFRunLoopRun();
            CFRelease(source as CFTypeRef);
            CFRelease(tap as CFTypeRef);
            drop(Box::from_raw(raw));
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;

    pub fn run(state: ListenerState) {
        use rdev::{listen, Event, EventType, Key};
        let res = listen(move |event: Event| {
            let at = now_ms();
            match &event.event_type {
                EventType::KeyPress(Key::Escape) => {
                    if !super::super::common::agent_action_recent() && DOUBLE_ESC.press(at) {
                        (state.on_escape_twice)();
                    }
                    dispatch(&state, "key", at);
                }
                EventType::KeyPress(_) => dispatch(&state, "key", at),
                EventType::ButtonPress(_) => dispatch(&state, "mouse", at),
                EventType::MouseMove { .. } => dispatch(&state, "pointer_move", at),
                EventType::Wheel { .. } => dispatch(&state, "wheel", at),
                _ => {}
            }
        });
        if let Err(e) = res {
            eprintln!("全局输入监听启动失败（可能缺少辅助功能/输入监听权限）：{e:?}");
        }
    }
}

/// Start the global listener. `on_input` receives user input events (with `agent` set for our own
/// recent injections); `on_escape_twice` fires when Escape is pressed twice within one second.
pub fn start(on_input: Arc<dyn Fn(UserInput) + Send + Sync>, on_escape_twice: Arc<dyn Fn() + Send + Sync>) -> Result<(), String> {
    let state = ListenerState { on_input, on_escape_twice };
    std::thread::Builder::new()
        .name("qingluo-input-listener".into())
        .spawn(move || platform::run(state))
        .map(|_| ())
        .map_err(|e| format!("无法启动全局输入监听线程：{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_escape_fires_only_within_one_second() {
        let d = DoubleEsc::new();
        assert!(!d.press(10_000));
        assert!(d.press(10_400));
        // The third press starts a fresh sequence instead of firing again immediately.
        assert!(!d.press(10_600));
        assert!(d.press(11_500));
        // More than one second apart is not a double press.
        assert!(!d.press(13_000));
        assert!(!d.press(14_200));
    }

    #[test]
    fn double_escape_ignores_zero_initial_timestamp() {
        let d = DoubleEsc::new();
        // A timestamp smaller than the window must not pair with the zero-initialised state.
        assert!(!d.press(500));
    }
}
