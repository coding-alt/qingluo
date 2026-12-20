use crate::types::*;
use enigo::{Axis, Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use image::imageops::FilterType;
use std::sync::atomic::{AtomicI64, Ordering};

pub static LAST_AGENT_ACTION_MS: AtomicI64 = AtomicI64::new(0);

pub fn now_ms() -> i64 { chrono_like_now() }

fn chrono_like_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Remember that the agent posted input, so the global listener can tell its own events from the user's.
pub fn mark_agent_action() { LAST_AGENT_ACTION_MS.store(now_ms(), Ordering::SeqCst); }
pub fn agent_action_recent() -> bool { now_ms() - LAST_AGENT_ACTION_MS.load(Ordering::SeqCst) < 180 }

pub fn enigo() -> PlatformResult<Enigo> {
    Enigo::new(&Settings::default()).map_err(|e| PlatformError::new(format!("无法初始化输入控制：{e}。请检查辅助功能权限。")))
}

fn encode_frame(img: image::RgbaImage, max_edge: u32, quality: u8) -> PlatformResult<(Vec<u8>, u32, u32)> {
    let (ow, oh) = (img.width(), img.height());
    if ow == 0 || oh == 0 { return Err(PlatformError::new("截取到的画面是空的")); }
    let (fw, fh) = crate::scale::fit_frame(ow, oh, max_edge);
    let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
    let rgb = if (fw, fh) != (ow, oh) { image::imageops::resize(&rgb, fw, fh, FilterType::Triangle) } else { rgb };
    let mut buf = Vec::with_capacity((fw * fh / 8) as usize + 1024);
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality.clamp(30, 95));
    enc.encode(&rgb, fw, fh, image::ExtendedColorType::Rgb8).map_err(|e| PlatformError::new(format!("画面压缩失败：{e}")))?;
    Ok((buf, fw, fh))
}

pub fn capture(req: &CaptureRequest) -> PlatformResult<Frame> {
    if let Some(target) = &req.private_target {
        return capture_window(target, req);
    }
    let cursor = cursor_position().unwrap_or((0, 0));
    let monitors = xcap::Monitor::all().map_err(|e| PlatformError::new(format!("无法读取显示器列表：{e}")))?;
    if monitors.is_empty() { return Err(PlatformError::new("没有检测到可用的显示器")); }
    let chosen = monitors.iter().find(|m| {
        let (x, y, w, h) = (m.x().unwrap_or(0), m.y().unwrap_or(0), m.width().unwrap_or(0) as i32, m.height().unwrap_or(0) as i32);
        cursor.0 >= x && cursor.0 < x + w && cursor.1 >= y && cursor.1 < y + h
    }).or_else(|| monitors.iter().find(|m| m.is_primary().unwrap_or(false))).unwrap_or(&monitors[0]);
    let origin = [chosen.x().unwrap_or(0), chosen.y().unwrap_or(0)];
    let display_size = [chosen.width().unwrap_or(0), chosen.height().unwrap_or(0)];
    let scale = chosen.scale_factor().unwrap_or(1.0) as f64;
    let img = chosen.capture_image().map_err(|e| PlatformError::new(format!("截屏失败：{e}。请确认已授予录屏权限（macOS：系统设置 → 隐私与安全性 → 录屏与系统录音）")))?;
    let (jpeg, w, h) = encode_frame(img, req.max_edge, req.jpeg_quality)?;
    Ok(Frame { jpeg, width: w, height: h, captured_at_ms: now_ms(), display_origin: origin, display_size, scale_factor: scale, target: None, mime: "image/jpeg".into() })
}

fn capture_window(target: &AppTarget, req: &CaptureRequest) -> PlatformResult<Frame> {
    #[cfg(target_os = "macos")]
    {
        return capture_window_macos(target, req);
    }
    #[cfg(not(target_os = "macos"))]
    {
        return capture_window_xcap(target, req);
    }
}

/// macOS：用 CoreGraphics 枚举窗口（xcap 在 macOS 26 上会漏窗口），再用系统自带的 screencapture -l 截图。
#[cfg(target_os = "macos")]
fn capture_window_macos(target: &AppTarget, req: &CaptureRequest) -> PlatformResult<Frame> {
    let windows: Vec<super::imp::WindowInfo> = super::imp::list_windows_cg().into_iter()
        .filter(|w| w.pid == target.pid && w.width >= 10.0 && w.height >= 10.0)
        .collect();
    if windows.is_empty() {
        return Err(PlatformError::new(format!("没有找到「{}」的可见窗口（pid {}）", target.app_name, target.pid)));
    }
    // 优先用任务绑定的那个窗口，其次用该应用面积最大的窗口（通常是主窗口）。
    let pick = target.window_id.and_then(|id| windows.iter().position(|w| w.id == id))
        .unwrap_or_else(|| windows.iter().enumerate().max_by(|a, b| (a.1.width * a.1.height).partial_cmp(&(b.1.width * b.1.height)).unwrap_or(std::cmp::Ordering::Equal)).map(|(i, _)| i).unwrap_or(0));
    let win = &windows[pick];
    // Fail closed: the window must still belong to the bound application.
    if !target.app_name.is_empty() && !win.app_name.is_empty() && !win.app_name.eq_ignore_ascii_case(&target.app_name) && !win.app_name.contains(&target.app_name) && !target.app_name.contains(&win.app_name) {
        return Err(PlatformError::new(format!("窗口所属应用已变为「{}」，与绑定的「{}」不一致", win.app_name, target.app_name)));
    }
    let origin = [win.x.round() as i32, win.y.round() as i32];
    let display_size = [win.width.round() as u32, win.height.round() as u32];
    let mut frame = screencapture_window(target, win.id, origin, display_size, req)?;
    if !win.title.is_empty() {
        if let Some(t) = frame.target.as_mut() { t.title = win.title.clone(); t.window_id = Some(win.id); }
    }
    Ok(frame)
}

#[cfg(not(target_os = "macos"))]
fn capture_window_xcap(target: &AppTarget, req: &CaptureRequest) -> PlatformResult<Frame> {
    let windows = xcap::Window::all().map_err(|e| PlatformError::new(format!("无法读取窗口列表：{e}")))?;
    let candidates: Vec<_> = windows.into_iter().filter(|w| {
        w.pid().unwrap_or(0) == target.pid && w.width().unwrap_or(0) > 10 && w.height().unwrap_or(0) > 10 && !w.is_minimized().unwrap_or(false)
    }).collect();
    // 优先用任务绑定的那个窗口，其次用该应用当前聚焦的窗口，最后退回第一个可见窗口。
    let pick = target.window_id.and_then(|id| candidates.iter().position(|w| w.id().map(|x| x as u64 == id).unwrap_or(false)))
        .or_else(|| candidates.iter().position(|w| w.is_focused().unwrap_or(false)))
        .unwrap_or(0);
    let Some(win) = candidates.into_iter().nth(pick) else {
        return Err(PlatformError::new(format!("没有找到「{}」的可见窗口", target.app_name)));
    };
    let app_name = win.app_name().unwrap_or_default();
    // Fail closed: the window must still belong to the bound application.
    if !target.app_name.is_empty() && !app_name.is_empty() && !app_name.eq_ignore_ascii_case(&target.app_name) && !app_name.contains(&target.app_name) && !target.app_name.contains(&app_name) {
        return Err(PlatformError::new(format!("窗口所属应用已变为「{app_name}」，与绑定的「{}」不一致", target.app_name)));
    }
    let origin = [win.x().unwrap_or(0), win.y().unwrap_or(0)];
    let display_size = [win.width().unwrap_or(0), win.height().unwrap_or(0)];
    let img = win.capture_image().map_err(|e| PlatformError::new(format!("无法截取「{}」窗口：{e}", target.app_name)))?;
    let (jpeg, w, h) = encode_frame(img, req.max_edge, req.jpeg_quality)?;
    let mut t = target.clone();
    t.window_id = Some(win.id().unwrap_or(0) as u64);
    t.title = win.title().unwrap_or_default();
    Ok(Frame { jpeg, width: w, height: h, captured_at_ms: now_ms(), display_origin: origin, display_size, scale_factor: 1.0, target: Some(t), mime: "image/jpeg".into() })
}

#[cfg(target_os = "macos")]
fn screencapture_window(target: &AppTarget, window_id: u64, origin: [i32; 2], display_size: [u32; 2], req: &CaptureRequest) -> PlatformResult<Frame> {
    let path = std::env::temp_dir().join(format!("qingluo-window-{}-{}.jpg", std::process::id(), now_ms()));
    let out = std::process::Command::new("/usr/sbin/screencapture")
        .args(["-x", "-o", "-l", &window_id.to_string(), "-t", "jpg"])
        .arg(&path)
        .output()
        .map_err(|e| PlatformError::new(format!("窗口截图失败：{e}")))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&path);
        return Err(PlatformError::new(format!("窗口截图失败：{}", String::from_utf8_lossy(&out.stderr).trim())));
    }
    let bytes = match std::fs::read(&path) { Ok(b) => b, Err(e) => { let _ = std::fs::remove_file(&path); return Err(PlatformError::new(format!("读取窗口截图失败：{e}"))); } };
    let _ = std::fs::remove_file(&path);
    let img = image::load_from_memory(&bytes).map_err(|e| PlatformError::new(format!("解析窗口截图失败：{e}")))?.to_rgba8();
    let (jpeg, w, h) = encode_frame(img, req.max_edge, req.jpeg_quality)?;
    let mut t = target.clone();
    t.window_id = Some(window_id);
    Ok(Frame { jpeg, width: w, height: h, captured_at_ms: now_ms(), display_origin: origin, display_size, scale_factor: 1.0, target: Some(t), mime: "image/jpeg".into() })
}

pub fn displays() -> PlatformResult<Vec<DisplayInfo>> {
    let monitors = xcap::Monitor::all().map_err(|e| PlatformError::new(format!("无法读取显示器列表：{e}")))?;
    Ok(monitors.into_iter().map(|m| DisplayInfo { id: m.id().unwrap_or(0), name: m.name().unwrap_or_default(), x: m.x().unwrap_or(0), y: m.y().unwrap_or(0), width: m.width().unwrap_or(0), height: m.height().unwrap_or(0), scale_factor: m.scale_factor().unwrap_or(1.0) as f64, primary: m.is_primary().unwrap_or(false) }).collect())
}

pub fn screen_size() -> PlatformResult<(u32, u32)> {
    let ds = displays()?;
    let d = ds.iter().find(|d| d.primary).or_else(|| ds.first()).ok_or_else(|| PlatformError::new("没有检测到显示器"))?;
    Ok((d.width, d.height))
}

pub fn cursor_position() -> PlatformResult<(i32, i32)> {
    #[cfg(target_os = "macos")]
    {
        return super::imp::cursor_pos_cg();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let mut e = enigo()?;
        e.location().map_err(|e| PlatformError::new(format!("无法读取鼠标位置：{e}")))
    }
}

pub fn list_targets() -> PlatformResult<Vec<AppTarget>> {
    #[cfg(target_os = "macos")]
    {
        let mut out = Vec::new();
        for w in super::imp::list_windows_cg() {
            if w.app_name.trim().is_empty() || w.width < 80.0 || w.height < 60.0 { continue; }
            if out.iter().any(|t: &AppTarget| t.pid == w.pid && t.title == w.title) { continue; }
            out.push(AppTarget { app_name: w.app_name, pid: w.pid, start_time: 0, title: w.title, window_id: Some(w.id), exe: None });
        }
        out.sort_by(|a, b| a.app_name.cmp(&b.app_name));
        return Ok(out);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let windows = xcap::Window::all().map_err(|e| PlatformError::new(format!("无法读取窗口列表：{e}")))?;
        let mut out = Vec::new();
        for w in windows {
            let name = w.app_name().unwrap_or_default();
            let title = w.title().unwrap_or_default();
            let (ww, wh) = (w.width().unwrap_or(0), w.height().unwrap_or(0));
            if name.trim().is_empty() || ww < 80 || wh < 60 { continue; }
            let pid = w.pid().unwrap_or(0);
            if out.iter().any(|t: &AppTarget| t.pid == pid && t.title == title) { continue; }
            out.push(AppTarget { app_name: name, pid, start_time: 0, title, window_id: Some(w.id().unwrap_or(0) as u64), exe: None });
        }
        out.sort_by(|a, b| a.app_name.cmp(&b.app_name));
        Ok(out)
    }
}

pub fn active_target() -> PlatformResult<Option<AppTarget>> {
    #[cfg(target_os = "macos")]
    {
        return Ok(super::imp::frontmost_window_cg());
    }
    #[cfg(not(target_os = "macos"))]
    {
        let windows = xcap::Window::all().map_err(|e| PlatformError::new(format!("无法读取窗口列表：{e}")))?;
        for w in windows {
            if w.is_focused().unwrap_or(false) {
                return Ok(Some(AppTarget { app_name: w.app_name().unwrap_or_default(), pid: w.pid().unwrap_or(0), start_time: 0, title: w.title().unwrap_or_default(), window_id: Some(w.id().unwrap_or(0) as u64), exe: None }));
            }
        }
        Ok(None)
    }
}

pub fn clipboard_get() -> PlatformResult<String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| PlatformError::new(format!("无法读取剪贴板：{e}")))?;
    cb.get_text().map_err(|e| PlatformError::new(format!("剪贴板里没有文字：{e}")))
}

pub fn clipboard_set(text: &str) -> PlatformResult<()> {
    let mut cb = arboard::Clipboard::new().map_err(|e| PlatformError::new(format!("无法写入剪贴板：{e}")))?;
    cb.set_text(text.to_string()).map_err(|e| PlatformError::new(format!("无法写入剪贴板：{e}")))
}

fn map_key(k: &str) -> Key {
    match k.to_ascii_lowercase().as_str() {
        "cmd" | "meta" | "super" | "win" => Key::Meta,
        "ctrl" | "control" => Key::Control,
        "alt" | "option" => Key::Alt,
        "shift" => Key::Shift,
        "enter" | "return" => Key::Return,
        "esc" | "escape" => Key::Escape,
        "tab" => Key::Tab,
        "space" => Key::Space,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "f1" => Key::F1, "f2" => Key::F2, "f3" => Key::F3, "f4" => Key::F4, "f5" => Key::F5, "f6" => Key::F6,
        "f7" => Key::F7, "f8" => Key::F8, "f9" => Key::F9, "f10" => Key::F10, "f11" => Key::F11, "f12" => Key::F12,
        other => {
            let ch = other.chars().next().unwrap_or(' ');
            Key::Unicode(ch.to_ascii_lowercase())
        }
    }
}

fn is_modifier(k: &str) -> bool { matches!(k.to_ascii_lowercase().as_str(), "cmd" | "meta" | "super" | "win" | "ctrl" | "control" | "alt" | "option" | "shift") }

pub fn key(keys: &[String], phase: KeyPhase) -> PlatformResult<()> {
    mark_agent_action();
    let mut e = enigo()?;
    match phase {
        KeyPhase::Press => {
            let mods: Vec<Key> = keys.iter().filter(|k| is_modifier(k)).map(|k| map_key(k)).collect();
            let normal: Vec<Key> = keys.iter().filter(|k| !is_modifier(k)).map(|k| map_key(k)).collect();
            for m in &mods { e.key(*m, Direction::Press).map_err(|e| PlatformError::new(format!("按键失败：{e}。请检查辅助功能权限。")))?; }
            for k in &normal {
                e.key(*k, Direction::Click).map_err(|er| PlatformError::new(format!("按键失败：{er}")))?;
            }
            for m in mods.iter().rev() { let _ = e.key(*m, Direction::Release); }
            if normal.is_empty() { for m in mods.iter().rev() { let _ = e.key(*m, Direction::Release); } }
        }
        KeyPhase::Down => { for k in keys { e.key(map_key(k), Direction::Press).map_err(|er| PlatformError::new(format!("按键失败：{er}")))?; } }
        KeyPhase::Up => { for k in keys.iter().rev() { e.key(map_key(k), Direction::Release).map_err(|er| PlatformError::new(format!("松开按键失败：{er}")))?; } }
    }
    Ok(())
}

pub fn drive(action: &DriveAction) -> PlatformResult<()> {
    mark_agent_action();
    let mut e = enigo()?;
    match action {
        DriveAction::MoveTo { x, y } => { e.move_mouse(*x, *y, Coordinate::Abs).map_err(|er| PlatformError::new(format!("移动鼠标失败：{er}")))?; }
        DriveAction::Click { x, y, button, count } => {
            e.move_mouse(*x, *y, Coordinate::Abs).map_err(|er| PlatformError::new(format!("移动鼠标失败：{er}")))?;
            let b = match button { MouseButton::Left => Button::Left, MouseButton::Right => Button::Right, MouseButton::Middle => Button::Middle };
            for _ in 0..(*count).max(1) {
                e.button(b, Direction::Click).map_err(|er| PlatformError::new(format!("点击失败：{er}。请检查辅助功能权限。")))?;
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
        }
        DriveAction::Drag { x1, y1, x2, y2 } => {
            e.move_mouse(*x1, *y1, Coordinate::Abs).map_err(|er| PlatformError::new(format!("移动鼠标失败：{er}")))?;
            e.button(Button::Left, Direction::Press).map_err(|er| PlatformError::new(format!("拖动失败：{er}")))?;
            for i in 1..=12 {
                let t = i as f32 / 12.0;
                let x = (*x1 as f32 + (*x2 - *x1) as f32 * t) as i32;
                let y = (*y1 as f32 + (*y2 - *y1) as f32 * t) as i32;
                let _ = e.move_mouse(x, y, Coordinate::Abs);
                std::thread::sleep(std::time::Duration::from_millis(12));
            }
            e.button(Button::Left, Direction::Release).map_err(|er| PlatformError::new(format!("拖动结束失败：{er}")))?;
        }
        DriveAction::Scroll { x, y, dx, dy } => {
            e.move_mouse(*x, *y, Coordinate::Abs).map_err(|er| PlatformError::new(format!("移动鼠标失败：{er}")))?;
            // Canonical dy > 0 means scroll down; enigo positive vertical scrolls up on most platforms.
            let steps = ((*dy).abs() / 60).clamp(1, 30);
            let step = if *dy >= 0 { -60 } else { 60 };
            for _ in 0..steps { let _ = e.scroll(step, Axis::Vertical); std::thread::sleep(std::time::Duration::from_millis(10)); }
            if *dx != 0 {
                let hs = ((*dx).abs() / 60).clamp(1, 30);
                let st = if *dx >= 0 { 60 } else { -60 };
                for _ in 0..hs { let _ = e.scroll(st, Axis::Horizontal); }
            }
        }
    }
    Ok(())
}

pub fn mouse_button(button: MouseButton, down: bool) -> PlatformResult<()> {
    mark_agent_action();
    let mut e = enigo()?;
    let b = match button { MouseButton::Left => Button::Left, MouseButton::Right => Button::Right, MouseButton::Middle => Button::Middle };
    e.button(b, if down { Direction::Press } else { Direction::Release }).map_err(|er| PlatformError::new(format!("鼠标按键失败：{er}")))
}

/// Drive-mode text input. Always pastes through the clipboard so Chinese IME never interferes,
/// then restores the user's clipboard if it still holds the pasted text.
pub fn type_text_drive(text: &str) -> PlatformResult<()> {
    mark_agent_action();
    let old = clipboard_get().ok();
    clipboard_set(text)?;
    let mut e = enigo()?;
    let (m, v) = if cfg!(target_os = "macos") { (Key::Meta, Key::Unicode('v')) } else { (Key::Control, Key::Unicode('v')) };
    e.key(m, Direction::Press).map_err(|er| PlatformError::new(format!("粘贴失败：{er}")))?;
    e.key(v, Direction::Click).map_err(|er| PlatformError::new(format!("粘贴失败：{er}")))?;
    let _ = e.key(m, Direction::Release);
    std::thread::sleep(std::time::Duration::from_millis(180));
    if let Some(old) = old {
        if clipboard_get().ok().as_deref() == Some(text) { let _ = clipboard_set(&old); }
    }
    Ok(())
}

pub fn shell_open(target: &str, background: bool) -> PlatformResult<()> {
    use std::process::Command;
    let res = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        if background { c.arg("-g"); }
        c.arg(target).spawn()
    } else {
        Command::new("cmd").args(["/C", "start", "", target]).spawn()
    };
    res.map(|_| ()).map_err(|e| PlatformError::new(format!("无法打开「{target}」：{e}")))
}

pub fn reveal_in_folder(path: &str) -> PlatformResult<()> {
    use std::process::Command;
    if cfg!(target_os = "macos") {
        Command::new("open").args(["-R", path]).spawn().map(|_| ()).map_err(|e| PlatformError::new(format!("无法在访达中显示：{e}")))
    } else {
        Command::new("explorer").args(["/select,", path]).spawn().map(|_| ()).map_err(|e| PlatformError::new(format!("无法在资源管理器中显示：{e}")))
    }
}
