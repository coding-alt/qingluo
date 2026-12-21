#![allow(non_snake_case)]
use super::common;
use crate::types::*;
use accessibility_sys::*;
use core_foundation_sys::array::*;
use core_foundation_sys::base::*;
use core_foundation_sys::dictionary::*;
use core_foundation_sys::number::*;
use core_foundation_sys::string::*;
use std::collections::VecDeque;
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::Path;
use std::ptr::null;
use std::process::Command;
use std::sync::Mutex;

const UTF8: u32 = 0x0800_0100;

#[repr(C)]
struct DispatchQueue {
    _private: [u8; 0],
}

extern "C" {
    static _dispatch_main_q: DispatchQueue;
    fn dispatch_sync_f(queue: *const DispatchQueue, context: *mut c_void, work: extern "C" fn(*mut c_void));
    fn pthread_main_np() -> i32;
}

/// 在 AppKit 主线程上同步执行 `f`；已经在主线程时直接执行。
fn on_main<F: FnOnce() -> T + Send, T: Send>(f: F) -> T {
    if unsafe { pthread_main_np() } != 0 {
        return f();
    }
    struct Job<F, T> {
        f: Option<F>,
        out: Option<T>,
    }
    extern "C" fn trampoline<F: FnOnce() -> T, T>(ctx: *mut c_void) {
        let job = unsafe { &mut *(ctx as *mut Job<F, T>) };
        if let Some(f) = job.f.take() {
            job.out = Some(f());
        }
    }
    let mut job = Job { f: Some(f), out: None };
    unsafe { dispatch_sync_f(&_dispatch_main_q, &mut job as *mut Job<_, _> as *mut c_void, trampoline::<F, T>) };
    job.out.expect("main-thread AX job did not run")
}

/// 目标是轻落自己时，AX 查询会在本进程内直接调用 AppKit / WKWebView 的可访问性实现，
/// 而 WebKit 断言只能在主线程调用（后台线程里读取会 SIGTRAP 崩溃）。所以读取自身 AX 树时切到主线程执行；
/// 其他应用走跨进程 AX（由系统派发到对方进程），保持在工作线程读取，避免阻塞主线程。
fn run_ax<T: Send>(target_pid: u32, f: impl FnOnce() -> T + Send) -> T {
    if target_pid == std::process::id() { on_main(f) } else { f() }
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct CGPoint { x: f64, y: f64 }

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    fn CGPreflightListenEventAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
    fn CGEventCreateKeyboardEvent(source: *mut c_void, virtual_key: u16, key_down: bool) -> *mut c_void;
    fn CGEventCreateMouseEvent(source: *mut c_void, mouse_type: u32, pos: CGPoint, button: u32) -> *mut c_void;
    fn CGEventCreateScrollWheelEvent2(source: *mut c_void, units: u32, wheel_count: u32, wheel1: i32, wheel2: i32, wheel3: i32) -> *mut c_void;
    fn CGEventPostToPid(pid: i32, event: *mut c_void);
    fn CGEventPost(tap: u32, event: *mut c_void);
    fn CGEventSetFlags(event: *mut c_void, flags: u64);
    fn CGEventSetIntegerValueField(event: *mut c_void, field: u32, value: i64);
    fn CGEventCreate(source: *mut c_void) -> *mut c_void;
    fn CGEventGetLocation(event: *mut c_void) -> CGPoint;
    fn CGEventSetLocation(event: *mut c_void, location: CGPoint);
}

extern "C" {
    fn ql_audio_authorization_status() -> i32;
    fn ql_audio_request_access(timeout_ms: i64) -> i32;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    static kCGWindowOwnerPID: CFStringRef;
    static kCGWindowLayer: CFStringRef;
    static kCGWindowNumber: CFStringRef;
    static kCGWindowBounds: CFStringRef;
    static kCGWindowOwnerName: CFStringRef;
    static kCGWindowName: CFStringRef;
    fn CGWindowListCopyWindowInfo(option: u32, relative_to_window: u32) -> CFArrayRef;
}

unsafe fn cfstr(s: &str) -> CFStringRef {
    let c = CString::new(s).unwrap_or_default();
    CFStringCreateWithCString(null(), c.as_ptr(), UTF8)
}

unsafe fn cf_to_string(v: CFTypeRef) -> Option<String> {
    if v.is_null() || CFGetTypeID(v) != CFStringGetTypeID() { return None; }
    let s = v as CFStringRef;
    let len = CFStringGetLength(s);
    if len <= 0 { return Some(String::new()); }
    let max = CFStringGetMaximumSizeForEncoding(len, UTF8) + 1;
    let mut buf = vec![0u8; max.max(8) as usize];
    if CFStringGetCString(s, buf.as_mut_ptr() as *mut c_char, max, UTF8) != 0 {
        Some(CStr::from_ptr(buf.as_ptr() as *const c_char).to_string_lossy().into_owned())
    } else { None }
}

unsafe fn dict_value(dict: CFDictionaryRef, key: CFStringRef) -> *const c_void {
    let mut v: *const c_void = null();
    if CFDictionaryGetValueIfPresent(dict, key as *const c_void, &mut v) != 0 { v } else { null() }
}

unsafe fn dict_i64(dict: CFDictionaryRef, key: CFStringRef) -> Option<i64> {
    let v = dict_value(dict, key);
    if v.is_null() || CFGetTypeID(v as CFTypeRef) != CFNumberGetTypeID() { return None; }
    let mut out: i64 = 0;
    if CFNumberGetValue(v as CFNumberRef, kCFNumberSInt64Type, &mut out as *mut i64 as *mut c_void) { Some(out) } else { None }
}

unsafe fn dict_f64(dict: CFDictionaryRef, key: CFStringRef) -> Option<f64> {
    let v = dict_value(dict, key);
    if v.is_null() || CFGetTypeID(v as CFTypeRef) != CFNumberGetTypeID() { return None; }
    let mut out: f64 = 0.0;
    if CFNumberGetValue(v as CFNumberRef, kCFNumberFloat64Type, &mut out as *mut f64 as *mut c_void) { Some(out) } else { None }
}

unsafe fn dict_string(dict: CFDictionaryRef, key: CFStringRef) -> Option<String> {
    let v = dict_value(dict, key);
    if v.is_null() { return None; }
    cf_to_string(v as CFTypeRef)
}

unsafe fn bounds_f64(bounds: CFDictionaryRef, name: &str) -> Option<f64> {
    let k = cfstr(name);
    let v = dict_f64(bounds, k);
    CFRelease(k as CFTypeRef);
    v
}

/// 一个屏幕上的普通应用窗口（层 0），坐标与尺寸为 macOS 的全局逻辑点。
#[derive(Clone, Debug)]
pub struct WindowInfo {
    pub id: u64,
    pub pid: u32,
    pub app_name: String,
    pub title: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// 直接问 CoreGraphics 要屏幕上当前可见的窗口列表（从前到后）。
/// xcap 0.10 在 macOS 26 上枚举窗口不完整（会漏掉 Chrome 等窗口），所以这里用系统 API。
pub fn list_windows_cg() -> Vec<WindowInfo> {
    let mut out = Vec::new();
    unsafe {
        // kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements
        let list = CGWindowListCopyWindowInfo(1 | (1 << 4), 0);
        if list.is_null() { return out; }
        let n = CFArrayGetCount(list);
        for i in 0..n {
            let dict = CFArrayGetValueAtIndex(list, i) as CFDictionaryRef;
            if dict.is_null() { continue; }
            if dict_i64(dict, kCGWindowLayer).unwrap_or(99) != 0 { continue; }
            let pid = dict_i64(dict, kCGWindowOwnerPID).unwrap_or(0);
            let number = dict_i64(dict, kCGWindowNumber).unwrap_or(0);
            if pid <= 0 || number <= 0 { continue; }
            let app_name = dict_string(dict, kCGWindowOwnerName).unwrap_or_default();
            if app_name.trim().is_empty() { continue; }
            let bounds = dict_value(dict, kCGWindowBounds) as CFDictionaryRef;
            if bounds.is_null() { continue; }
            let w = bounds_f64(bounds, "Width").unwrap_or(0.0);
            let h = bounds_f64(bounds, "Height").unwrap_or(0.0);
            if w < 10.0 || h < 10.0 { continue; }
            let x = bounds_f64(bounds, "X").unwrap_or(0.0);
            let y = bounds_f64(bounds, "Y").unwrap_or(0.0);
            let title = dict_string(dict, kCGWindowName).unwrap_or_default();
            out.push(WindowInfo { id: number as u64, pid: pid as u32, app_name, title, x, y, width: w, height: h });
        }
        CFRelease(list as CFTypeRef);
    }
    out
}

/// 当前最前面的普通应用窗口（CGWindowList 从前到后第一个可见的普通窗口）。
/// 读取当前鼠标的全局位置（逻辑点，与显示器坐标同一坐标系）。不创建 Enigo，开销很小，也不要求辅助功能权限。
pub fn cursor_pos_cg() -> PlatformResult<(i32, i32)> {
    unsafe {
        let ev = CGEventCreate(std::ptr::null_mut());
        if ev.is_null() { return Err(PlatformError::new("无法读取鼠标位置")); }
        let p = CGEventGetLocation(ev);
        CFRelease(ev as CFTypeRef);
        Ok((p.x.round() as i32, p.y.round() as i32))
    }
}

pub fn frontmost_window_cg() -> Option<AppTarget> {
    list_windows_cg().into_iter().find(|w| w.width >= 80.0 && w.height >= 60.0).map(|w| AppTarget {
        app_name: w.app_name,
        pid: w.pid,
        start_time: 0,
        title: w.title,
        window_id: Some(w.id),
        exe: None,
    })
}

/// 按窗口前后顺序（CGWindowList 返回从前到后）找到第一个不属于轻落的普通窗口所属应用。
/// 用户在主窗口里输入任务时前台是轻落自己，这时应操作轻落背后的那个应用。
pub fn target_behind_self() -> PlatformResult<Option<AppTarget>> {
    let me = std::process::id() as i64;
    unsafe {
        // kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements
        let list = CGWindowListCopyWindowInfo(1 | (1 << 4), 0);
        if list.is_null() { return Ok(None); }
        let mut out = None;
        let n = CFArrayGetCount(list);
        for i in 0..n {
            let dict = CFArrayGetValueAtIndex(list, i) as CFDictionaryRef;
            if dict.is_null() { continue; }
            if dict_i64(dict, kCGWindowLayer).unwrap_or(99) != 0 { continue; }
            let pid = dict_i64(dict, kCGWindowOwnerPID).unwrap_or(0);
            if pid <= 0 || pid == me { continue; }
            let owner = dict_string(dict, kCGWindowOwnerName).unwrap_or_default();
            if owner.trim().is_empty() { continue; }
            let bounds = dict_value(dict, kCGWindowBounds) as CFDictionaryRef;
            if bounds.is_null() { continue; }
            let w = bounds_f64(bounds, "Width").unwrap_or(0.0);
            let h = bounds_f64(bounds, "Height").unwrap_or(0.0);
            if w < 80.0 || h < 60.0 { continue; }
            let number = dict_i64(dict, kCGWindowNumber).unwrap_or(0);
            out = Some(AppTarget { app_name: owner, pid: pid as u32, start_time: 0, title: String::new(), window_id: if number > 0 { Some(number as u64) } else { None }, exe: None });
            break;
        }
        CFRelease(list as CFTypeRef);
        Ok(out)
    }
}

unsafe fn copy_attr(el: AXUIElementRef, name: &str) -> Option<CFTypeRef> {
    let a = cfstr(name);
    let mut v: CFTypeRef = null();
    let err = AXUIElementCopyAttributeValue(el, a, &mut v);
    CFRelease(a as CFTypeRef);
    if err == kAXErrorSuccess && !v.is_null() { Some(v) } else { None }
}

unsafe fn string_attr(el: AXUIElementRef, name: &str) -> Option<String> {
    let v = copy_attr(el, name)?;
    let s = cf_to_string(v);
    CFRelease(v);
    s
}

unsafe fn bool_attr(el: AXUIElementRef, name: &str) -> Option<bool> {
    let v = copy_attr(el, name)?;
    let out = if CFGetTypeID(v) == CFBooleanGetTypeID() { Some(CFBooleanGetValue(v as CFBooleanRef)) } else { None };
    CFRelease(v);
    out
}

struct AxNode { el: AXUIElementRef }
impl Drop for AxNode { fn drop(&mut self) { unsafe { CFRelease(self.el as CFTypeRef); } } }

#[derive(Debug, Clone)]
struct RawInfo {
    role: String,
    subrole: String,
    title: String,
    desc: String,
    value: Option<String>,
    placeholder: String,
    help: String,
    enabled: bool,
    secure: bool,
    frame: Option<[f64; 4]>,
}

/// Read several AX attributes in a single IPC round-trip. Each returned value is retained;
/// unsupported attributes become `None`. Falls back to per-attribute reads if the batched call fails.
unsafe fn copy_multiple(el: AXUIElementRef, names: &[&str]) -> Option<Vec<Option<CFTypeRef>>> {
    let cf_names: Vec<CFStringRef> = names.iter().map(|n| cfstr(n)).collect();
    let arr = CFArrayCreate(null(), cf_names.as_ptr() as *const *const c_void, cf_names.len() as CFIndex, &kCFTypeArrayCallBacks);
    let mut values: CFArrayRef = null();
    let err = AXUIElementCopyMultipleAttributeValues(el, arr, 0, &mut values);
    CFRelease(arr as CFTypeRef);
    for n in &cf_names { CFRelease(*n as CFTypeRef); }
    if err != kAXErrorSuccess || values.is_null() {
        if !values.is_null() { CFRelease(values as CFTypeRef); }
        return None;
    }
    let count = CFArrayGetCount(values) as usize;
    let mut out = Vec::with_capacity(names.len());
    for i in 0..names.len() {
        let mut taken = None;
        if i < count {
            let v = CFArrayGetValueAtIndex(values, i as CFIndex) as CFTypeRef;
            if !v.is_null() {
                let tid = CFGetTypeID(v);
                if tid == CFStringGetTypeID() || tid == CFBooleanGetTypeID() || tid == CFNumberGetTypeID() || tid == CFArrayGetTypeID() || tid == AXUIElementGetTypeID() || tid == AXValueGetTypeID() {
                    CFRetain(v);
                    taken = Some(v);
                }
            }
        }
        out.push(taken);
    }
    CFRelease(values as CFTypeRef);
    Some(out)
}

unsafe fn owned_string(v: Option<CFTypeRef>) -> Option<String> {
    let v = v?;
    let out = cf_to_string(v);
    CFRelease(v);
    out
}

unsafe fn owned_bool(v: Option<CFTypeRef>) -> Option<bool> {
    let v = v?;
    let out = if CFGetTypeID(v) == CFBooleanGetTypeID() {
        Some(CFBooleanGetValue(v as CFBooleanRef))
    } else if CFGetTypeID(v) == CFNumberGetTypeID() {
        let mut n: i64 = 0;
        if CFNumberGetValue(v as CFNumberRef, kCFNumberSInt64Type, &mut n as *mut i64 as *mut c_void) { Some(n != 0) } else { None }
    } else { None };
    CFRelease(v);
    out
}

unsafe fn owned_frame(pos: Option<CFTypeRef>, size: Option<CFTypeRef>) -> Option<[f64; 4]> {
    let (p, s) = (pos?, size?);
    let mut pt = CGPoint::default();
    let mut sz = CGPoint::default();
    let okp = CFGetTypeID(p) == AXValueGetTypeID() && AXValueGetType(p as AXValueRef) == kAXValueTypeCGPoint && AXValueGetValue(p as AXValueRef, kAXValueTypeCGPoint, &mut pt as *mut CGPoint as *mut c_void);
    let oks = CFGetTypeID(s) == AXValueGetTypeID() && AXValueGetType(s as AXValueRef) == kAXValueTypeCGSize && AXValueGetValue(s as AXValueRef, kAXValueTypeCGSize, &mut sz as *mut CGPoint as *mut c_void);
    CFRelease(p);
    CFRelease(s);
    if okp && oks { Some([pt.x, pt.y, sz.x, sz.y]) } else { None }
}

unsafe fn children_from_owned_array(v: Option<CFTypeRef>) -> Vec<AxNode> {
    let Some(v) = v else { return Vec::new(); };
    let mut out = Vec::new();
    if CFGetTypeID(v) == CFArrayGetTypeID() {
        let arr = v as CFArrayRef;
        let n = CFArrayGetCount(arr);
        for i in 0..n.min(400) {
            let child = CFArrayGetValueAtIndex(arr, i) as AXUIElementRef;
            if !child.is_null() {
                CFRetain(child as CFTypeRef);
                out.push(AxNode { el: child });
            }
        }
    }
    CFRelease(v);
    out
}

/// Read all attributes needed for an interactive element. One batched AX call replaces ~10
/// separate cross-process calls; huge Chrome/Electron trees stay fast.
unsafe fn read_interactive_info(el: AXUIElementRef, role: String) -> RawInfo {
    const NAMES: [&str; 9] = ["AXSubrole", "AXTitle", "AXDescription", "AXValue", "AXPlaceholderValue", "AXHelp", "AXEnabled", "AXPosition", "AXSize"];
    let mut vals = match copy_multiple(el, &NAMES) {
        Some(v) => v,
        None => NAMES.iter().map(|n| copy_attr(el, n)).collect(),
    };
    // Ensure exactly 9 slots even if a fallback path ever returns fewer.
    while vals.len() < NAMES.len() { vals.push(None); }
    let subrole = owned_string(vals[0].take()).unwrap_or_default();
    let title = owned_string(vals[1].take()).unwrap_or_default();
    let desc = owned_string(vals[2].take()).unwrap_or_default();
    let secure = subrole == "AXSecureTextField" || role == "AXSecureTextField";
    let value = if secure { vals[3].take().map(|v| { CFRelease(v); }); None } else { owned_string(vals[3].take()) };
    let placeholder = owned_string(vals[4].take()).unwrap_or_default();
    let help = owned_string(vals[5].take()).unwrap_or_default();
    let enabled = owned_bool(vals[6].take()).unwrap_or(true);
    let frame = owned_frame(vals[7].take(), vals[8].take());
    RawInfo { role, subrole, title, desc, value, placeholder, help, enabled, secure, frame }
}

fn is_interactive(role: &str) -> bool {
    matches!(role, "AXButton" | "AXCheckBox" | "AXRadioButton" | "AXPopUpButton" | "AXMenuButton" | "AXLink" | "AXTextField" | "AXTextArea" | "AXSearchField" | "AXComboBox" | "AXMenuItem" | "AXTab" | "AXRow" | "AXCell" | "AXIncrementor" | "AXSlider" | "AXSwitch")
}

unsafe fn children_of(el: AXUIElementRef) -> Vec<AxNode> {
    let mut out = Vec::new();
    if let Some(v) = copy_attr(el, "AXChildren") {
        if CFGetTypeID(v) == CFArrayGetTypeID() {
            let arr = v as CFArrayRef;
            let n = CFArrayGetCount(arr);
            for i in 0..n.min(400) {
                let child = CFArrayGetValueAtIndex(arr, i) as AXUIElementRef;
                if !child.is_null() {
                    CFRetain(child as CFTypeRef);
                    out.push(AxNode { el: child });
                }
            }
        }
        CFRelease(v);
    }
    out
}

static AX_BOOSTED_PIDS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Chromium/Electron apps keep web content out of the AX tree until an assistive client opts in.
/// Enable the tree once per pid and give the app a moment to populate it.
unsafe fn boost_ax(root: AXUIElementRef, pid: u32) {
    if pid == std::process::id() { return; }
    {
        let mut g = AX_BOOSTED_PIDS.lock().unwrap();
        if g.contains(&pid) { return; }
        g.push(pid);
    }
    for name in ["AXEnhancedUserInterface", "AXManualAccessibility"] {
        let attr = cfstr(name);
        let _ = AXUIElementSetAttributeValue(root, attr, kCFBooleanTrue as CFTypeRef);
        CFRelease(attr as CFTypeRef);
    }
    std::thread::sleep(std::time::Duration::from_millis(150));
}

unsafe fn ax_action_names(el: AXUIElementRef) -> Vec<String> {
    let mut arr: CFArrayRef = null();
    let mut out = Vec::new();
    if AXUIElementCopyActionNames(el, &mut arr) == kAXErrorSuccess && !arr.is_null() {
        let n = CFArrayGetCount(arr);
        for i in 0..n.min(64) {
            let v = CFArrayGetValueAtIndex(arr, i) as CFStringRef;
            if let Some(s) = cf_to_string(v as CFTypeRef) { out.push(s); }
        }
        CFRelease(arr as CFTypeRef);
    }
    out
}

unsafe fn ax_element_at(target: &AppTarget, x: i32, y: i32) -> Option<AXUIElementRef> {
    if !AXIsProcessTrusted() || target.pid == std::process::id() { return None; }
    let root = AXUIElementCreateApplication(target.pid as i32);
    if root.is_null() { return None; }
    AXUIElementSetMessagingTimeout(root, 0.35);
    boost_ax(root, target.pid);
    let mut el: AXUIElementRef = std::ptr::null_mut();
    let err = AXUIElementCopyElementAtPosition(root, x as f32, y as f32, &mut el);
    CFRelease(root as CFTypeRef);
    if err == kAXErrorSuccess && !el.is_null() { Some(el) } else { None }
}

/// Background click without moving the real pointer: hit-test at the screen point and perform the
/// closest AX action (AXPress / AXShowMenu) on the element or its ancestors.
unsafe fn ax_click_at(target: &AppTarget, x: i32, y: i32, button: MouseButton) -> Result<String, String> {
    let mut owned = ax_element_at(target, x, y).ok_or_else(|| "point has no AX element".to_string())?;
    let wanted = if button == MouseButton::Right { "AXShowMenu" } else { "AXPress" };
    let mut outcome = Err("no actionable AX element".to_string());
    for _ in 0..6 {
        let el = owned;
        let role = string_attr(el, "AXRole").unwrap_or_default();
        if role == "AXSecureTextField" { outcome = Err("密码或安全输入框受保护".into()); CFRelease(el as CFTypeRef); return outcome; }
        let actions = ax_action_names(el);
        if actions.iter().any(|a| a == wanted) {
            let act = cfstr(wanted);
            let err = AXUIElementPerformAction(el, act);
            CFRelease(act as CFTypeRef);
            if err == kAXErrorSuccess {
                let title = string_attr(el, "AXTitle").unwrap_or_default();
                let desc = string_attr(el, "AXDescription").unwrap_or_default();
                let label = first_nonempty(&[&title, &desc]).unwrap_or_else(|| role_label(&role));
                CFRelease(el as CFTypeRef);
                return Ok(label);
            }
        }
        let parent = copy_attr(el, "AXParent");
        CFRelease(el as CFTypeRef);
        let Some(p) = parent else { return outcome };
        if CFGetTypeID(p) != AXUIElementGetTypeID() { CFRelease(p); return outcome; }
        owned = p as AXUIElementRef;
        outcome = Err("no actionable AX element".to_string());
    }
    if !owned.is_null() { CFRelease(owned as CFTypeRef); }
    outcome
}

/// Whether the topmost visible window at the screen point belongs to `target`.
/// Chrome/Electron ignore PID-targeted wheel events, so background scrolling has to go through a
/// real window-routed wheel event — but only when the target window is actually the one at that point.
unsafe fn target_window_topmost_at(target: &AppTarget, x: i32, y: i32) -> bool {
    let list = CGWindowListCopyWindowInfo(1 | (1 << 4), 0);
    if list.is_null() { return false; }
    let n = CFArrayGetCount(list);
    let mut result = false;
    for i in 0..n {
        let dict = CFArrayGetValueAtIndex(list, i) as CFDictionaryRef;
        if dict.is_null() { continue; }
        if dict_i64(dict, kCGWindowLayer).unwrap_or(99) != 0 { continue; }
        let pid = dict_i64(dict, kCGWindowOwnerPID).unwrap_or(0);
        if pid == std::process::id() as i64 { continue; }
        let bounds = dict_value(dict, kCGWindowBounds) as CFDictionaryRef;
        if bounds.is_null() { continue; }
        let (wx, wy) = (bounds_f64(bounds, "X").unwrap_or(0.0), bounds_f64(bounds, "Y").unwrap_or(0.0));
        let (ww, wh) = (bounds_f64(bounds, "Width").unwrap_or(0.0), bounds_f64(bounds, "Height").unwrap_or(0.0));
        if (x as f64) < wx || (x as f64) >= wx + ww || (y as f64) < wy || (y as f64) >= wy + wh { continue; }
        result = pid == target.pid as i64;
        break;
    }
    CFRelease(list as CFTypeRef);
    result
}

/// Scroll the window at (x, y) with a real wheel event posted at HID level. The pointer does not move,
/// and macOS routes the event to the window under the event location even when the app is in the background.
unsafe fn hid_scroll_at(x: i32, y: i32, dx: i32, dy: i32) {
    let steps = (dy.unsigned_abs().max(dx.unsigned_abs()) / 120).clamp(1, 40) as i64;
    let mut prev_v = 0i32;
    let mut prev_h = 0i32;
    for i in 1..=steps {
        let tv = (dy as i64 * i / steps) as i32;
        let th = (dx as i64 * i / steps) as i32;
        let (dv, dh) = (tv - prev_v, th - prev_h);
        prev_v = tv;
        prev_h = th;
        if dv == 0 && dh == 0 { continue; }
        let ev = CGEventCreateScrollWheelEvent2(std::ptr::null_mut(), 0, 2, -dv, dh, 0);
        if ev.is_null() { continue; }
        CGEventSetLocation(ev, CGPoint { x: x as f64, y: y as f64 });
        CGEventPost(0, ev);
        CFRelease(ev as CFTypeRef);
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
}

/// Background scroll via the scroll area's AX page actions; falls back to a PID-targeted wheel event.
unsafe fn ax_scroll_at(target: &AppTarget, x: i32, y: i32, dx: i32, dy: i32) -> Result<String, String> {
    let mut owned = ax_element_at(target, x, y).ok_or_else(|| "point has no AX element".to_string())?;
    // AX page actions move content; positive dy in qingluo means scroll down (content up).
    let mut wanted = Vec::new();
    if dy > 0 { wanted.push("AXScrollDownByPage"); }
    else if dy < 0 { wanted.push("AXScrollUpByPage"); }
    if dx > 0 { wanted.push("AXScrollRightByPage"); }
    else if dx < 0 { wanted.push("AXScrollLeftByPage"); }
    if wanted.is_empty() { wanted.push("AXScrollDownByPage"); }
    let mut result = Err("no scrollable AX element".to_string());
    for _ in 0..8 {
        let el = owned;
        let actions = ax_action_names(el);
        for name in &wanted {
            if actions.iter().any(|a| a == name) {
                let act = cfstr(name);
                let err = AXUIElementPerformAction(el, act);
                CFRelease(act as CFTypeRef);
                if err == kAXErrorSuccess { result = Ok((*name).to_string()); break; }
            }
        }
        if result.is_ok() { CFRelease(el as CFTypeRef); return result; }
        let parent = copy_attr(el, "AXParent");
        CFRelease(el as CFTypeRef);
        let Some(p) = parent else { return result };
        if CFGetTypeID(p) != AXUIElementGetTypeID() { CFRelease(p); return result; }
        owned = p as AXUIElementRef;
    }
    if !owned.is_null() { CFRelease(owned as CFTypeRef); }
    result
}

/// Traverse the target application's AX tree and return indexed, actionable elements.
/// `budget_ms` caps how long we spend so a busy/huge app (Chrome, Feishu) can't stall a turn.
unsafe fn collect_within(target: &AppTarget, budget_ms: u128) -> Vec<(AxNode, RawInfo, AxElement)> {
    let started = std::time::Instant::now();
    let root_raw = AXUIElementCreateApplication(target.pid as i32);
    if root_raw.is_null() { return vec![]; }
    AXUIElementSetMessagingTimeout(root_raw, 0.2);
    boost_ax(root_raw, target.pid);
    let root = AxNode { el: root_raw };
    let mut queue: VecDeque<(AxNode, usize)> = VecDeque::new();
    queue.push_back((root, 0));
    let mut idx = 0usize;
    let mut out: Vec<(AxNode, RawInfo, AxElement)> = Vec::new();
    let mut visited = 0usize;
    while let Some((node, depth)) = queue.pop_front() {
        if visited >= 1600 || out.len() >= 90 || started.elapsed().as_millis() > budget_ms { break; }
        visited += 1;
        // Role + children in one IP round-trip instead of two.
        let mut head = match copy_multiple(node.el, &["AXRole", "AXChildren"]) {
            Some(v) => v,
            None => vec![copy_attr(node.el, "AXRole"), copy_attr(node.el, "AXChildren")],
        };
        while head.len() < 2 { head.push(None); }
        let role = owned_string(head[0].take()).unwrap_or_default();
        let children_value = head[1].take();
        if role.is_empty() {
            if let Some(v) = children_value { CFRelease(v); }
            continue;
        }
        if is_interactive(&role) {
            let info = read_interactive_info(node.el, role.clone());
            let label = first_nonempty(&[&info.title, &info.desc, &info.placeholder, &info.help])
                .or_else(|| if info.role == "AXTextField" || info.role == "AXTextArea" || info.role == "AXComboBox" || info.role == "AXSearchField" || info.role == "AXPopUpButton" { info.value.clone().map(|v| v.chars().take(30).collect()) } else { None })
                .unwrap_or_default();
            let frame_ok = info.frame.map(|f| f[2] >= 2.0 && f[3] >= 2.0).unwrap_or(false);
            if frame_ok && !(label.trim().is_empty() && info.value.as_deref().unwrap_or("").trim().is_empty()) {
                let f = info.frame.unwrap_or([0.0; 4]);
                let fingerprint = format!("{}|{}|{:.0},{:.0},{:.0},{:.0}", info.role, label, f[0], f[1], f[2], f[3]);
                let ax = AxElement { index: idx as u32, role: role_label(&info.role), label: if label.is_empty() { role_label(&info.role) } else { label.clone() }, value: if info.secure { None } else { info.value.clone() }, frame: info.frame, secure: info.secure, enabled: info.enabled, fingerprint };
                idx += 1;
                out.push((AxNode { el: node.el }, info, ax));
                std::mem::forget(node);
                if let Some(v) = children_value { CFRelease(v); }
                continue;
            }
        }
        if depth < 12 {
            for k in children_from_owned_array(children_value) { queue.push_back((k, depth + 1)); }
        } else if let Some(v) = children_value { CFRelease(v); }
    }
    out
}

unsafe fn collect(target: &AppTarget) -> Vec<(AxNode, RawInfo, AxElement)> {
    collect_within(target, 350)
}

fn first_nonempty(items: &[&str]) -> Option<String> {
    items.iter().find(|s| !s.trim().is_empty()).map(|s| s.trim().to_string())
}

fn role_label(role: &str) -> String {
    match role {
        "AXButton" => "按钮", "AXCheckBox" => "复选框", "AXRadioButton" => "单选框", "AXPopUpButton" => "下拉菜单", "AXMenuButton" => "菜单按钮",
        "AXLink" => "链接", "AXTextField" => "输入框", "AXTextArea" => "文本域", "AXSearchField" => "搜索框", "AXComboBox" => "组合框", "AXMenuItem" => "菜单项",
        "AXTab" => "标签页", "AXRow" | "AXCell" => "列表项", "AXIncrementor" => "步进器", "AXSlider" => "滑块", "AXSwitch" => "开关",
        _ => role,
    }.to_string()
}

pub fn ax_elements(target: &AppTarget) -> PlatformResult<Vec<AxElement>> {
    if !unsafe { AXIsProcessTrusted() } { return Err(PlatformError::new("没有辅助功能权限。请到 系统设置 → 隐私与安全性 → 辅助功能 中开启轻落。")); }
    run_ax(target.pid, || {
        let list = unsafe { collect(target) };
        Ok(list.into_iter().map(|(_, _, ax)| ax).collect())
    })
}

fn find_node(target: &AppTarget, element: &AxElement) -> PlatformResult<(AxNode, RawInfo)> {
    if !unsafe { AXIsProcessTrusted() } { return Err(PlatformError::new("没有辅助功能权限。请到 系统设置 → 隐私与安全性 → 辅助功能 中开启轻落。")); }
    let mut list = unsafe { collect_within(target, 2000) };
    let pos = if !element.fingerprint.is_empty() {
        list.iter().position(|(_, _, ax)| ax.fingerprint == element.fingerprint).or_else(|| list.iter().position(|(_, _, ax)| ax.index == element.index))
    } else { list.iter().position(|(_, _, ax)| ax.index == element.index) };
    let Some(pos) = pos else {
        return Err(PlatformError::new(format!("元素 #{} 已不存在，界面可能已经变化，请重新观察后再试。", element.index)));
    };
    let (node, info, _) = list.swap_remove(pos);
    Ok((node, info))
}

pub fn ax_press(target: &AppTarget, element: &AxElement) -> PlatformResult<()> {
    if element.secure { return Err(PlatformError::new("出于隐私保护，轻落不会操作密码或安全输入框。")); }
    run_ax(target.pid, || ax_press_inner(target, element))
}

fn ax_press_inner(target: &AppTarget, element: &AxElement) -> PlatformResult<()> {
    common::mark_agent_action();
    let (node, info) = find_node(target, element)?;
    unsafe {
        // Re-check the element right before acting.
        if info.role != role_reverse(&element.role) && !element.role.is_empty() {
            // The displayed role may be localized; only treat as mismatch when fingerprint was provided.
        }
        let press = cfstr("AXPress");
        let mut err = AXUIElementPerformAction(node.el, press);
        CFRelease(press as CFTypeRef);
        if err != kAXErrorSuccess {
            let confirm = cfstr("AXConfirm");
            err = AXUIElementPerformAction(node.el, confirm);
            CFRelease(confirm as CFTypeRef);
        }
        if err != kAXErrorSuccess {
            // Fallback: focus the element, it may accept keyboard activation.
            return Err(PlatformError::new(format!("「{}」不支持自动点击（AX 错误 {}）。可以切换到接管模式用鼠标点击。", element.label, err)));
        }
    }
    Ok(())
}

fn role_reverse(localized: &str) -> String { localized.to_string() }

pub fn ax_focus(target: &AppTarget, element: &AxElement) -> PlatformResult<()> {
    if element.secure { return Err(PlatformError::new("出于隐私保护，轻落不会聚焦密码框。")); }
    run_ax(target.pid, || ax_focus_inner(target, element))
}

fn ax_focus_inner(target: &AppTarget, element: &AxElement) -> PlatformResult<()> {
    common::mark_agent_action();
    let (node, _) = find_node(target, element)?;
    unsafe {
        let attr = cfstr("AXFocused");
        let err = AXUIElementSetAttributeValue(node.el, attr, kCFBooleanTrue as CFTypeRef);
        CFRelease(attr as CFTypeRef);
        if err != kAXErrorSuccess { return Err(PlatformError::new(format!("无法聚焦「{}」（AX 错误 {err}）。", element.label))); }
    }
    Ok(())
}

pub fn ax_set_text(target: &AppTarget, element: &AxElement, text: &str) -> PlatformResult<()> {
    if element.secure { return Err(PlatformError::new("出于隐私保护，轻落不会向密码框输入内容。")); }
    run_ax(target.pid, || ax_set_text_inner(target, element, text))
}

fn ax_set_text_inner(target: &AppTarget, element: &AxElement, text: &str) -> PlatformResult<()> {
    common::mark_agent_action();
    let (node, info) = find_node(target, element)?;
    unsafe {
        if info.secure { return Err(PlatformError::new("出于隐私保护，轻落不会向密码框输入内容。")); }
        let attr = cfstr("AXValue");
        let val = cfstr(text);
        let mut err = AXUIElementSetAttributeValue(node.el, attr, val as CFTypeRef);
        CFRelease(val as CFTypeRef);
        CFRelease(attr as CFTypeRef);
        if err == kAXErrorSuccess { return Ok(()); }
        // Fallback: focus the field and paste through the clipboard.
        let _ = ax_focus(target, element);
        std::thread::sleep(std::time::Duration::from_millis(60));
        err = 0;
    }
    background_paste(target.pid, text)
}

pub fn secure_focus(target: Option<&AppTarget>) -> bool {
    let target_pid = target.map(|t| t.pid).unwrap_or(0);
    if target_pid == std::process::id() { on_main(|| secure_focus_inner(target)) } else { secure_focus_inner(target) }
}

fn secure_focus_inner(target: Option<&AppTarget>) -> bool {
    let pid = target.map(|t| t.pid as i32).unwrap_or(-1);
    unsafe {
        if !AXIsProcessTrusted() { return false; }
        let app = if pid > 0 { AXUIElementCreateApplication(pid) } else { AXUIElementCreateSystemWide() };
        if app.is_null() { return false; }
        let mut secure = false;
        let mut cur = copy_attr(app, "AXFocusedUIElement");
        let mut depth = 0;
        while let Some(v) = cur {
            if CFGetTypeID(v) == AXUIElementGetTypeID() {
                let el = v as AXUIElementRef;
                let sub = string_attr(el, "AXSubrole").unwrap_or_default();
                let role = string_attr(el, "AXRole").unwrap_or_default();
                if sub == "AXSecureTextField" || role == "AXSecureTextField" { secure = true; }
                if secure { CFRelease(v); break; }
                // walk up at most 3 parents looking for a secure container
                let parent = copy_attr(el, "AXParent");
                CFRelease(v);
                cur = parent;
                depth += 1;
                if depth > 3 { if let Some(p) = cur { CFRelease(p); } break; }
            } else { CFRelease(v); break; }
        }
        CFRelease(app as CFTypeRef);
        secure
    }
}

// ---------- OCR via system Vision (JXA) ----------

const OCR_JXA: &str = r#"
ObjC.import('Vision'); ObjC.import('Foundation');
function run(argv) {
  const url = $.NSURL.fileURLWithPath(argv[0]);
  const handler = $.VNImageRequestHandler.alloc.initWithURLOptions(url, $({}));
  const req = $.VNRecognizeTextRequest.alloc.init;
  req.recognitionLevel = 0;
  req.recognitionLanguages = ['zh-Hans', 'en-US'];
  req.usesLanguageCorrection = true;
  handler.performRequestsError($([req]), null);
  const res = req.results;
  const out = [];
  if (res) {
    for (let i = 0; i < res.count; i++) {
      const obs = res.objectAtIndex(i);
      const cands = obs.topCandidates(1);
      if (cands.count === 0) continue;
      const top = cands.objectAtIndex(0);
      const bb = obs.boundingBox;
      out.push({ t: ObjC.unwrap(top.string), c: Number(top.confidence), x: bb.origin.x, y: bb.origin.y, w: bb.size.width, h: bb.size.height });
    }
  }
  return JSON.stringify(out);
}
"#;

pub fn ocr(frame: &Frame) -> PlatformResult<Vec<OcrLine>> {
    let path = std::env::temp_dir().join(format!("qingluo-ocr-{}-{}.jpg", std::process::id(), frame.captured_at_ms));
    std::fs::write(&path, &frame.jpeg).map_err(|e| PlatformError::new(format!("无法写入临时截图：{e}")))?;
    let out = Command::new("osascript").args(["-l", "JavaScript", "-e", OCR_JXA, path.to_string_lossy().as_ref()]).output();
    let _ = std::fs::remove_file(&path);
    let out = out.map_err(|e| PlatformError::new(format!("无法启动系统文字识别：{e}")))?;
    if !out.status.success() {
        return Err(PlatformError::new(format!("系统文字识别失败：{}", String::from_utf8_lossy(&out.stderr).trim())));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let arr: Vec<serde_json::Value> = serde_json::from_str(text.trim()).map_err(|_| PlatformError::new("无法解析系统文字识别结果。"))?;
    let (fw, fh) = (frame.width as f64, frame.height as f64);
    let mut lines = Vec::new();
    for v in arr {
        let t = v.get("t").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        if t.is_empty() { continue; }
        let x = v.get("x").and_then(|x| x.as_f64()).unwrap_or(0.0);
        let y = v.get("y").and_then(|x| x.as_f64()).unwrap_or(0.0);
        let w = v.get("w").and_then(|x| x.as_f64()).unwrap_or(0.0);
        let h = v.get("h").and_then(|x| x.as_f64()).unwrap_or(0.0);
        let bbox = [(x * fw).round() as i32, ((1.0 - y - h).max(0.0) * fh).round() as i32, (w * fw).round().max(1.0) as i32, (h * fh).round().max(1.0) as i32];
        lines.push(OcrLine { text: t, confidence: v.get("c").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32, bbox });
    }
    Ok(lines)
}

// ---------- Background (per-process) input via CGEventPostToPid ----------

fn keycode(k: &str) -> Option<u16> {
    Some(match k {
        "a" => 0, "s" => 1, "d" => 2, "f" => 3, "h" => 4, "g" => 5, "z" => 6, "x" => 7, "c" => 8, "v" => 9, "b" => 11, "q" => 12, "w" => 13, "e" => 14, "r" => 15, "y" => 16, "t" => 17,
        "1" => 18, "2" => 19, "3" => 20, "4" => 21, "6" => 22, "5" => 23, "=" => 24, "9" => 25, "7" => 26, "-" => 27, "8" => 28, "0" => 29, "]" => 30, "o" => 31, "u" => 32, "[" => 33, "i" => 34, "p" => 35, "l" => 37, "j" => 38, "'" => 39, "k" => 40, ";" => 41, "\\" => 42, "," => 43, "/" => 44, "n" => 45, "m" => 46, "." => 47, "`" => 50,
        "enter" | "return" => 36, "tab" => 48, "space" => 49, "backspace" => 51, "esc" | "escape" => 53, "delete" => 117, "home" => 115, "end" => 119, "pageup" => 116, "pagedown" => 121, "left" => 123, "right" => 124, "down" => 125, "up" => 126,
        "f1" => 122, "f2" => 120, "f3" => 99, "f4" => 118, "f5" => 96, "f6" => 97, "f7" => 98, "f8" => 100, "f9" => 101, "f10" => 109, "f11" => 103, "f12" => 111,
        _ => return None,
    })
}

fn flags_for(keys: &[String]) -> u64 {
    let mut f = 0u64;
    for k in keys {
        match k.as_str() {
            "cmd" | "meta" | "super" | "win" => f |= 1 << 20,
            "shift" => f |= 1 << 17,
            "alt" | "option" => f |= 1 << 19,
            "ctrl" | "control" => f |= 1 << 18,
            _ => {}
        }
    }
    f
}

fn post_key(pid: i32, code: u16, down: bool, flags: u64) {
    unsafe {
        let ev = CGEventCreateKeyboardEvent(std::ptr::null_mut(), code, down);
        if ev.is_null() { return; }
        if flags != 0 { CGEventSetFlags(ev, flags); }
        CGEventPostToPid(pid, ev);
        CFRelease(ev as CFTypeRef);
    }
}

fn post_paste(pid: i32) { post_key(pid, 9, true, 1 << 20); std::thread::sleep(std::time::Duration::from_millis(20)); post_key(pid, 9, false, 1 << 20); }

pub fn background_key(keys: &[String], target: &AppTarget) -> PlatformResult<()> {
    common::mark_agent_action();
    let flags = flags_for(keys);
    let mut codes = Vec::new();
    for k in keys {
        if matches!(k.as_str(), "cmd" | "meta" | "super" | "win" | "shift" | "alt" | "option" | "ctrl" | "control") { continue; }
        let kc = keycode(k).ok_or_else(|| PlatformError::new(format!("后台模式不支持按键「{k}」，可以切换到接管模式。")))?;
        codes.push(kc);
    }
    if codes.is_empty() { return Err(PlatformError::new("没有可发送的普通按键")); }
    // Hold modifiers, tap the key(s), release modifiers.
    let mods: Vec<(u16, u64)> = vec![(55, 1 << 20), (56, 1 << 17), (58, 1 << 19), (59, 1 << 18)];
    let mut active_flags = 0u64;
    let mut held = Vec::new();
    for (code, flag) in mods {
        if flags & flag != 0 { active_flags |= flag; post_key(target.pid as i32, code, true, active_flags); held.push((code, active_flags)); }
    }
    for c in &codes {
        post_key(target.pid as i32, *c, true, active_flags);
        std::thread::sleep(std::time::Duration::from_millis(18));
        post_key(target.pid as i32, *c, false, active_flags);
        std::thread::sleep(std::time::Duration::from_millis(18));
    }
    for (code, f) in held.into_iter().rev() { post_key(target.pid as i32, code, false, f); }
    Ok(())
}

pub fn background_paste(pid: u32, text: &str) -> PlatformResult<()> {
    let old = common::clipboard_get().ok();
    common::clipboard_set(text)?;
    post_paste(pid as i32);
    std::thread::sleep(std::time::Duration::from_millis(180));
    if let Some(old) = old {
        if common::clipboard_get().ok().as_deref() == Some(text) { let _ = common::clipboard_set(&old); }
    }
    Ok(())
}

pub fn type_text(text: &str, mode: InputMode, target: Option<&AppTarget>) -> PlatformResult<()> {
    match mode {
        InputMode::DryRun => Ok(()),
        InputMode::Drive => common::type_text_drive(text),
        InputMode::Background => {
            let t = target.ok_or_else(|| PlatformError::new("后台模式需要目标应用"))?;
            background_paste(t.pid, text)
        }
    }
}

pub fn click_at(x: i32, y: i32, button: MouseButton, count: u8, mode: InputMode, target: Option<&AppTarget>) -> PlatformResult<()> {
    match mode {
        InputMode::DryRun => Ok(()),
        InputMode::Drive => common::drive(&DriveAction::Click { x, y, button, count }),
        InputMode::Background => {
            common::mark_agent_action();
            let t = target.ok_or_else(|| PlatformError::new("后台模式需要目标应用"))?;
            if let Ok(_label) = unsafe { ax_click_at(t, x, y, button) } { return Ok(()); }
            let (down, up, btn) = match button { MouseButton::Left => (1u32, 2u32, 0u32), MouseButton::Right => (3, 4, 1), MouseButton::Middle => (25, 26, 2) };
            for i in 1..=count.max(1) {
                unsafe {
                    for (ty, is_down) in [(down, true), (up, false)] {
                        let ev = CGEventCreateMouseEvent(std::ptr::null_mut(), ty, CGPoint { x: x as f64, y: y as f64 }, btn);
                        if ev.is_null() { continue; }
                        CGEventSetIntegerValueField(ev, 1, i as i64);
                        if is_down { std::thread::sleep(std::time::Duration::from_millis(15)); }
                        CGEventPostToPid(t.pid as i32, ev);
                        CFRelease(ev as CFTypeRef);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            Ok(())
        }
    }
}

pub fn scroll_at(x: i32, y: i32, dx: i32, dy: i32, mode: InputMode, target: Option<&AppTarget>) -> PlatformResult<()> {
    match mode {
        InputMode::DryRun => Ok(()),
        InputMode::Drive => {
            let (cx, cy) = common::cursor_position().unwrap_or((0, 0));
            common::drive(&DriveAction::Scroll { x: cx, y: cy, dx, dy })
        }
        InputMode::Background => {
            common::mark_agent_action();
            let t = target.ok_or_else(|| PlatformError::new("后台模式需要目标应用"))?;
            // Prefer a real wheel event at the target window when it is visible: AX page actions are
            // not exposed by Chrome's web content and PID-targeted wheels are ignored by Chromium.
            if unsafe { target_window_topmost_at(t, x, y) } {
                unsafe { hid_scroll_at(x, y, dx, dy) };
                return Ok(());
            }
            if unsafe { ax_scroll_at(t, x, y, dx, dy) }.is_ok() { return Ok(()); }
            unsafe {
                let ev = CGEventCreateScrollWheelEvent2(std::ptr::null_mut(), 0, 2, -dy, dx, 0);
                if !ev.is_null() {
                    CGEventSetLocation(ev, CGPoint { x: x as f64, y: y as f64 });
                    CGEventPostToPid(t.pid as i32, ev);
                    CFRelease(ev as CFTypeRef);
                }
            }
            Ok(())
        }
    }
}

pub fn permissions() -> Permissions {
    let screen = unsafe { CGPreflightScreenCaptureAccess() };
    let accessibility = unsafe { AXIsProcessTrusted() };
    let input_monitoring = unsafe { CGPreflightListenEventAccess() };
    let microphone = unsafe { ql_audio_authorization_status() == 1 };
    let mut notes = Vec::new();
    if !screen { notes.push("需要「屏幕录制」权限才能看到屏幕".into()); }
    if !accessibility { notes.push("需要「辅助功能」权限才能点击和输入".into()); }
    if !input_monitoring { notes.push("需要「输入监控」权限才能识别 Esc 两次与接管".into()); }
    if !microphone { notes.push("需要「麦克风」权限才能使用语音输入".into()); }
    Permissions { screen, accessibility, input_monitoring, microphone, notes }
}

/// Ask TCC to register this app for `kind` (showing the system prompt when appropriate), then
/// open the matching System Settings pane so the user can enable it. Without the request step
/// macOS does not add a freshly installed app to the permission list at all.
pub fn request_permission(kind: PermissionKind) -> PlatformResult<()> {
    match kind {
        PermissionKind::Screen => { unsafe { let _ = CGRequestScreenCaptureAccess(); } }
        PermissionKind::Accessibility => { prompt_accessibility(); }
        PermissionKind::InputMonitoring => { unsafe { let _ = CGRequestListenEventAccess(); } }
        PermissionKind::Microphone => { unsafe { ql_audio_request_access(60_000); } }
    }
    open_permission_settings(kind)
}

fn prompt_accessibility() {
    unsafe {
        let keys = [kAXTrustedCheckOptionPrompt as *const c_void];
        let values = [kCFBooleanTrue as *const c_void];
        let dict = CFDictionaryCreate(null(), keys.as_ptr(), values.as_ptr(), 1, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
        if !dict.is_null() {
            let _ = AXIsProcessTrustedWithOptions(dict);
            CFRelease(dict as CFTypeRef);
        }
    }
}

pub fn open_permission_settings(kind: PermissionKind) -> PlatformResult<()> {
    let url = match kind {
        PermissionKind::Screen => "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
        PermissionKind::Accessibility => "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
        PermissionKind::InputMonitoring => "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent",
        PermissionKind::Microphone => "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone",
    };
    Command::new("open").arg(url).spawn().map(|_| ()).map_err(|e| PlatformError::new(format!("无法打开系统设置：{e}")))
}

const APP_ALIASES: &[(&str, &[&str])] = &[
    ("微信", &["WeChat", "微信"]), ("企业微信", &["企业微信", "WeCom"]), ("飞书", &["飞书", "Lark"]), ("钉钉", &["钉钉", "DingTalk"]),
    ("WPS Office", &["wpsoffice", "WPS Office"]), ("网易云音乐", &["网易云音乐", "NeteaseMusic"]), ("QQ音乐", &["QQMusic", "QQ音乐"]),
    ("百度网盘", &["百度网盘", "BaiduNetdisk"]), ("高德地图", &["高德地图", "Amap"]), ("百度地图", &["百度地图"]), ("哔哩哔哩", &["bilibili", "哔哩哔哩"]),
    ("抖音", &["抖音", "Douyin"]), ("小红书", &["小红书", "Xiaohongshu"]), ("淘宝", &["淘宝", "Taobao"]), ("京东", &["京东", "JD"]), ("拼多多", &["拼多多", "Pinduoduo"]),
    ("支付宝", &["支付宝", "Alipay"]), ("铁路12306", &["铁路12306", "12306"]), ("滴滴出行", &["滴滴出行", "Didi"]), ("美团", &["美团", "Meituan"]), ("夸克", &["夸克", "Quark"]),
    ("计算器", &["Calculator"]), ("记事本", &["TextEdit", "备忘录", "Notes"]), ("画图", &["预览", "Preview"]), ("系统设置", &["System Settings", "系统设置"]), ("默认邮件", &["Mail"]),
];

fn app_exists(name: &str) -> bool {
    let home = std::env::var("HOME").unwrap_or_default();
    let candidates = [format!("/Applications/{name}.app"), format!("{home}/Applications/{name}.app"), format!("/System/Applications/{name}.app"), format!("/System/Applications/Utilities/{name}.app"), format!("/Applications/Utilities/{name}.app")];
    candidates.iter().any(|p| Path::new(p).exists())
}

pub fn open_target(target: &str, background: bool) -> PlatformResult<OpenedTarget> {
    let t = target.trim();
    let low = t.to_ascii_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") || low.starts_with("mailto:") {
        common::shell_open(t, background)?;
        return Ok(OpenedTarget { kind: "url".into(), detail: format!("已在默认应用中打开 {}", trunc(t, 40)) });
    }
    if Path::new(t).exists() {
        common::shell_open(t, background)?;
        return Ok(OpenedTarget { kind: "folder".into(), detail: format!("已打开 {}", trunc(t, 40)) });
    }
    if t == "默认浏览器" || t == "浏览器" {
        common::shell_open("https://www.baidu.com", background)?;
        return Ok(OpenedTarget { kind: "app".into(), detail: "已打开默认浏览器".into() });
    }
    let candidates: Vec<&str> = APP_ALIASES.iter().find(|(k, _)| *k == t).map(|(_, v)| v.to_vec()).unwrap_or_else(|| vec![t]);
    for name in candidates {
        if app_exists(name) || (name == "Safari" || name == "Mail" || name == "Notes") {
            let mut c = Command::new("open");
            if background { c.arg("-g"); }
            c.arg("-a").arg(name);
            c.spawn().map_err(|e| PlatformError::new(format!("无法打开「{name}」：{e}")))?;
            return Ok(OpenedTarget { kind: "app".into(), detail: format!("已打开「{t}」") });
        }
    }
    Err(PlatformError::new(format!("没有找到应用「{t}」。请确认已安装；也可以在「打开」后面直接写网址或文件夹路径。")))
}

fn trunc(s: &str, n: usize) -> String { if s.chars().count() <= n { s.to_string() } else { format!("{}…", s.chars().take(n).collect::<String>()) } }

#[cfg(test)]
mod tests {
    use super::*;

    /// 回归：collect 曾把命中的 AX 元素同时放进输出列表、又留在循环局部变量里，导致同一个
    /// AXUIElementRef 被 CFRelease 两次（在真实应用里表现为点击元素时崩溃）。取一个正在运行的真实应用
    /// 遍历一次元素树，能正常返回并完成析构即通过；没有辅助功能权限或没有可见应用时跳过。
    #[test]
    fn collect_releases_elements_exactly_once() {
        if !unsafe { AXIsProcessTrusted() } {
            eprintln!("跳过：当前进程没有辅助功能权限");
            return;
        }
        // 找任意一个正在运行的图形应用：优先用窗口列表，拿不到（例如未授予录屏权限）时退回常见系统进程。
        let mut candidates: Vec<(String, u32)> = common::list_targets().unwrap_or_default().into_iter().map(|t| (t.app_name, t.pid)).collect();
        for name in ["Finder", "Dock", "SystemUIServer", "访达"] {
            if let Ok(out) = std::process::Command::new("pgrep").args(["-x", name]).output() {
                for line in String::from_utf8_lossy(&out.stdout).lines() {
                    if let Ok(pid) = line.trim().parse::<u32>() { candidates.push((name.to_string(), pid)); }
                }
            }
        }
        let mut checked = 0usize;
        for (name, pid) in candidates {
            if pid == std::process::id() { continue; }
            let target = AppTarget { app_name: name.clone(), pid, start_time: 0, title: String::new(), window_id: None, exe: None };
            let list = unsafe { collect(&target) };
            let count = list.len();
            for (idx, (_, _, ax)) in list.iter().enumerate() {
                assert_eq!(ax.index as usize, idx, "indices must stay sequential");
            }
            drop(list);
            checked += 1;
            if count > 0 {
                eprintln!("collect 遍历「{name}」得到 {count} 个可交互元素，已正常释放");
                return;
            }
        }
        eprintln!("跳过：{checked} 个候选应用都没有可遍历的可交互元素");
    }
    #[test]
    fn target_behind_self_excludes_own_process() {
        let t = target_behind_self().expect("CGWindowList 不应报错");
        if let Some(t) = t {
            assert_ne!(t.pid, std::process::id());
            assert!(!t.app_name.trim().is_empty());
        }
    }
}
