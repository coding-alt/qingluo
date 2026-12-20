pub mod demo;
pub mod mock;
pub mod scale;
pub mod types;

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub mod native;

pub use mock::MockPlatform;
pub use types::*;

/// Platform abstraction over OS capture, accessibility, input, clipboard, OCR and permissions.
/// All core logic depends only on this trait so it can be unit-tested with `MockPlatform`.
pub trait Platform: Send + Sync {
    fn os(&self) -> OsKind;
    fn capture(&self, req: &CaptureRequest) -> PlatformResult<Frame>;
    fn displays(&self) -> PlatformResult<Vec<DisplayInfo>>;
    fn screen_size(&self) -> PlatformResult<(u32, u32)>;
    fn cursor_position(&self) -> PlatformResult<(i32, i32)>;
    fn list_targets(&self) -> PlatformResult<Vec<AppTarget>>;
    fn active_target(&self) -> PlatformResult<Option<AppTarget>>;
    /// 最近一个不是轻落自己的前台应用（用户在主窗口输入任务时，前台是轻落自己）。
    /// 默认实现从窗口列表里跳过自身；各平台可覆盖成按窗口前后顺序取「轻落背后的应用」。
    fn target_behind_self(&self) -> PlatformResult<Option<AppTarget>> {
        let me = std::process::id();
        Ok(self.list_targets()?.into_iter().find(|t| t.pid != me && t.pid != 0 && !t.app_name.trim().is_empty()))
    }
    fn ax_elements(&self, target: &AppTarget) -> PlatformResult<Vec<AxElement>>;
    fn ax_press(&self, target: &AppTarget, element: &AxElement) -> PlatformResult<()>;
    fn ax_focus(&self, target: &AppTarget, element: &AxElement) -> PlatformResult<()>;
    fn ax_set_text(&self, target: &AppTarget, element: &AxElement, text: &str) -> PlatformResult<()>;
    fn drive(&self, action: &DriveAction) -> PlatformResult<()>;
    /// Press or release a mouse button (used by `hold mouse` / `release mouse`).
    fn mouse_button(&self, button: MouseButton, down: bool) -> PlatformResult<()>;
    /// Press/down/up a key combination using the real keyboard (Drive mode).
    fn key(&self, keys: &[String], phase: KeyPhase) -> PlatformResult<()>;
    /// Send a key combination to the target app without stealing focus (Background mode).
    fn background_key(&self, keys: &[String], target: &AppTarget) -> PlatformResult<()>;
    fn type_text(&self, text: &str, mode: InputMode, target: Option<&AppTarget>) -> PlatformResult<()>;
    fn click_at(&self, x: i32, y: i32, button: MouseButton, count: u8, mode: InputMode, target: Option<&AppTarget>) -> PlatformResult<()>;
    fn scroll_at(&self, x: i32, y: i32, dx: i32, dy: i32, mode: InputMode, target: Option<&AppTarget>) -> PlatformResult<()>;
    fn clipboard_get(&self) -> PlatformResult<String>;
    fn clipboard_set(&self, text: &str) -> PlatformResult<()>;
    fn ocr(&self, frame: &Frame) -> PlatformResult<Vec<OcrLine>>;
    fn permissions(&self) -> Permissions;
    fn open_permission_settings(&self, kind: PermissionKind) -> PlatformResult<()>;
    /// Register the app with the OS permission system (prompting when needed) and open settings.
    fn request_permission(&self, kind: PermissionKind) -> PlatformResult<()> { self.open_permission_settings(kind) }
    fn open_target(&self, target: &str, background: bool) -> PlatformResult<OpenedTarget>;
    fn secure_focus(&self, target: Option<&AppTarget>) -> bool;
    fn reveal_in_folder(&self, path: &str) -> PlatformResult<()>;
}

/// 窗口列表里第一个不属于当前进程的应用窗口。
pub fn list_other_targets(platform: &dyn Platform) -> PlatformResult<Option<AppTarget>> {
    let me = std::process::id();
    Ok(platform.list_targets()?.into_iter().find(|t| t.pid != me && t.pid != 0 && !t.app_name.trim().is_empty()))
}

pub fn create_native_platform() -> PlatformResult<std::sync::Arc<dyn Platform>> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        Ok(std::sync::Arc::new(native::NativePlatform::new()?))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Err(PlatformError::new("轻落仅支持 macOS 与 Windows"))
    }
}

/// Start the global input listener (Esc twice + user-takeover detection).
pub fn start_input_listener(on_input: std::sync::Arc<dyn Fn(UserInput) + Send + Sync>, on_escape_twice: std::sync::Arc<dyn Fn() + Send + Sync>) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        native::listen::start(on_input, on_escape_twice)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (on_input, on_escape_twice);
        Err("当前系统不支持全局输入监听".into())
    }
}
