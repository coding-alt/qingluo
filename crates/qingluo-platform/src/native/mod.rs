pub mod common;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod imp;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod imp;
pub mod listen;

use crate::types::*;
use crate::Platform;

pub struct NativePlatform;

impl NativePlatform {
    pub fn new() -> PlatformResult<Self> { Ok(Self) }
}

macro_rules! delegate_bg {
    ($self:expr, $name:ident, $($arg:expr),*) => {};
}

impl Platform for NativePlatform {
    fn os(&self) -> OsKind { OsKind::current() }
    fn capture(&self, req: &CaptureRequest) -> PlatformResult<Frame> { common::capture(req) }
    fn displays(&self) -> PlatformResult<Vec<DisplayInfo>> { common::displays() }
    fn screen_size(&self) -> PlatformResult<(u32, u32)> { common::screen_size() }
    fn cursor_position(&self) -> PlatformResult<(i32, i32)> { common::cursor_position() }
    fn list_targets(&self) -> PlatformResult<Vec<AppTarget>> { common::list_targets() }
    fn active_target(&self) -> PlatformResult<Option<AppTarget>> { common::active_target() }
    fn target_behind_self(&self) -> PlatformResult<Option<AppTarget>> {
        match imp::target_behind_self() {
            Ok(Some(t)) => Ok(Some(t)),
            _ => crate::list_other_targets(self),
        }
    }
    fn ax_elements(&self, target: &AppTarget) -> PlatformResult<Vec<AxElement>> { imp::ax_elements(target) }
    fn ax_press(&self, target: &AppTarget, element: &AxElement) -> PlatformResult<()> { imp::ax_press(target, element) }
    fn ax_focus(&self, target: &AppTarget, element: &AxElement) -> PlatformResult<()> { imp::ax_focus(target, element) }
    fn ax_set_text(&self, target: &AppTarget, element: &AxElement, text: &str) -> PlatformResult<()> { imp::ax_set_text(target, element, text) }
    fn drive(&self, action: &DriveAction) -> PlatformResult<()> { common::drive(action) }
    fn mouse_button(&self, button: MouseButton, down: bool) -> PlatformResult<()> { common::mouse_button(button, down) }
    fn key(&self, keys: &[String], phase: KeyPhase) -> PlatformResult<()> { common::key(keys, phase) }
    fn background_key(&self, keys: &[String], target: &AppTarget) -> PlatformResult<()> { imp::background_key(keys, target) }
    fn type_text(&self, text: &str, mode: InputMode, target: Option<&AppTarget>) -> PlatformResult<()> { imp::type_text(text, mode, target) }
    fn click_at(&self, x: i32, y: i32, button: MouseButton, count: u8, mode: InputMode, target: Option<&AppTarget>) -> PlatformResult<()> { imp::click_at(x, y, button, count, mode, target) }
    fn scroll_at(&self, x: i32, y: i32, dx: i32, dy: i32, mode: InputMode, target: Option<&AppTarget>) -> PlatformResult<()> { imp::scroll_at(x, y, dx, dy, mode, target) }
    fn clipboard_get(&self) -> PlatformResult<String> { common::clipboard_get() }
    fn clipboard_set(&self, text: &str) -> PlatformResult<()> { common::clipboard_set(text) }
    fn ocr(&self, frame: &Frame) -> PlatformResult<Vec<OcrLine>> { imp::ocr(frame) }
    fn permissions(&self) -> Permissions { imp::permissions() }
    fn open_permission_settings(&self, kind: PermissionKind) -> PlatformResult<()> { imp::open_permission_settings(kind) }
    fn request_permission(&self, kind: PermissionKind) -> PlatformResult<()> { imp::request_permission(kind) }
    fn open_target(&self, target: &str, background: bool) -> PlatformResult<OpenedTarget> { imp::open_target(target, background) }
    fn secure_focus(&self, target: Option<&AppTarget>) -> bool { imp::secure_focus(target) }
    fn reveal_in_folder(&self, path: &str) -> PlatformResult<()> { common::reveal_in_folder(path) }
}
