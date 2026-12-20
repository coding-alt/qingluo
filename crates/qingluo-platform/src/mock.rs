use crate::types::*;
use crate::Platform;
use std::collections::VecDeque;
use std::sync::Mutex;

/// Scriptable in-memory platform used by unit tests and offline demos.
/// It never touches the real screen, pointer, clipboard or keyboard.
pub struct MockPlatform {
    pub calls: Mutex<Vec<String>>,
    pub frames: Mutex<VecDeque<Frame>>,
    pub elements: Mutex<Vec<AxElement>>,
    pub ocr_lines: Mutex<Vec<OcrLine>>,
    pub targets: Mutex<Vec<AppTarget>>,
    pub active: Mutex<Option<AppTarget>>,
    pub clipboard: Mutex<String>,
    pub cursor: Mutex<(i32, i32)>,
    pub screen: Mutex<(u32, u32)>,
    pub perms: Mutex<Permissions>,
    pub secure: Mutex<bool>,
    pub ax_fail: Mutex<bool>,
    pub os: OsKind,
    pub opened: Mutex<Vec<OpenedTarget>>,
    pub display_origin: Mutex<[i32; 2]>,
    pub display_size: Mutex<[u32; 2]>,
    pub scale: Mutex<f64>,
}

impl MockPlatform {
    pub fn new() -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            frames: Mutex::new(VecDeque::new()),
            elements: Mutex::new(Vec::new()),
            ocr_lines: Mutex::new(Vec::new()),
            targets: Mutex::new(Vec::new()),
            active: Mutex::new(None),
            clipboard: Mutex::new(String::new()),
            cursor: Mutex::new((100, 100)),
            screen: Mutex::new((1920, 1080)),
            perms: Mutex::new(Permissions { screen: true, accessibility: true, input_monitoring: true, microphone: true, notes: vec![] }),
            secure: Mutex::new(false),
            ax_fail: Mutex::new(false),
            os: OsKind::current(),
            opened: Mutex::new(Vec::new()),
            display_origin: Mutex::new([0, 0]),
            display_size: Mutex::new([1920, 1080]),
            scale: Mutex::new(1.0),
        }
    }

    pub fn demo() -> Self {
        let m = Self::new();
        let wechat = AppTarget { app_name: "微信".into(), pid: 4321, start_time: 1, title: "微信".into(), window_id: Some(1), exe: Some("WeChat".into()) };
        *m.targets.lock().unwrap() = vec![wechat.clone()];
        *m.active.lock().unwrap() = Some(wechat.clone());
        *m.elements.lock().unwrap() = vec![
            AxElement { index: 0, role: "输入框".into(), label: "输入框".into(), value: None, frame: Some([500.0, 400.0, 400.0, 60.0]), secure: false, enabled: true, fingerprint: "edit1".into() },
            AxElement { index: 1, role: "按钮".into(), label: "发送(S)".into(), value: None, frame: Some([920.0, 400.0, 80.0, 60.0]), secure: false, enabled: true, fingerprint: "btn-send".into() },
            AxElement { index: 2, role: "列表项".into(), label: "文件传输助手".into(), value: None, frame: Some([40.0, 120.0, 200.0, 56.0]), secure: false, enabled: true, fingerprint: "chat-filehelper".into() },
        ];
        *m.ocr_lines.lock().unwrap() = vec![
            OcrLine { text: "文件传输助手".into(), confidence: 0.98, bbox: [40, 120, 200, 56] },
            OcrLine { text: "发送(S)".into(), confidence: 0.96, bbox: [920, 800, 80, 60] },
            OcrLine { text: "输入框".into(), confidence: 0.90, bbox: [500, 800, 400, 60] },
            OcrLine { text: "支付".into(), confidence: 0.97, bbox: [1000, 700, 80, 40] },
        ];
        *m.frames.lock().unwrap() = VecDeque::from([mock_frame()]);
        m
    }

    pub fn record(&self, s: impl Into<String>) {
        self.calls.lock().unwrap().push(s.into());
    }
    pub fn calls(&self) -> Vec<String> { self.calls.lock().unwrap().clone() }
    pub fn clear_calls(&self) { self.calls.lock().unwrap().clear(); }
    pub fn set_elements(&self, els: Vec<AxElement>) { *self.elements.lock().unwrap() = els; }
    pub fn set_ocr(&self, lines: Vec<OcrLine>) { *self.ocr_lines.lock().unwrap() = lines; }
    pub fn push_frame(&self, frame: Frame) { self.frames.lock().unwrap().push_back(frame); }
}

impl Default for MockPlatform { fn default() -> Self { Self::new() } }

pub fn mock_frame_with_size(w: u32, h: u32) -> Frame {
    Frame {
        jpeg: b"\xff\xd8\xff\xd9".to_vec(),
        width: w,
        height: h,
        captured_at_ms: 0,
        display_origin: [0, 0],
        display_size: [1920, 1080],
        scale_factor: 1.0,
        target: None,
        mime: "image/jpeg".into(),
    }
}

pub fn mock_frame() -> Frame {
    let mut f = mock_frame_with_size(1280, 720);
    f.display_size = [1280, 720];
    f
}

impl Platform for MockPlatform {
    fn os(&self) -> OsKind { self.os }

    fn capture(&self, req: &CaptureRequest) -> PlatformResult<Frame> {
        let tag = match &req.private_target {
            Some(t) => format!("capture:private:{}:{}", t.app_name, t.pid),
            None => "capture:whole".into(),
        };
        self.record(tag);
        let mut frames = self.frames.lock().unwrap();
        if let Some(f) = frames.pop_front() {
            if frames.is_empty() { frames.push_back(f.clone()); }
            Ok(f)
        } else {
            Ok(mock_frame())
        }
    }

    fn displays(&self) -> PlatformResult<Vec<DisplayInfo>> {
        let size = *self.screen.lock().unwrap();
        Ok(vec![DisplayInfo { id: 1, name: "主显示器".into(), x: self.display_origin.lock().unwrap()[0], y: self.display_origin.lock().unwrap()[1], width: self.display_size.lock().unwrap()[0], height: self.display_size.lock().unwrap()[1], scale_factor: *self.scale.lock().unwrap(), primary: true }].into_iter().map(|mut d| { d.width = size.0; d.height = size.1; d }).collect())
    }

    fn screen_size(&self) -> PlatformResult<(u32, u32)> { Ok(*self.screen.lock().unwrap()) }

    fn cursor_position(&self) -> PlatformResult<(i32, i32)> { Ok(*self.cursor.lock().unwrap()) }

    fn list_targets(&self) -> PlatformResult<Vec<AppTarget>> { Ok(self.targets.lock().unwrap().clone()) }

    fn active_target(&self) -> PlatformResult<Option<AppTarget>> { Ok(self.active.lock().unwrap().clone()) }

    fn ax_elements(&self, target: &AppTarget) -> PlatformResult<Vec<AxElement>> {
        self.record(format!("ax_elements:{}", target.app_name));
        Ok(self.elements.lock().unwrap().clone())
    }

    fn ax_press(&self, target: &AppTarget, element: &AxElement) -> PlatformResult<()> {
        self.record(format!("ax_press:{}:#{}:{}", target.app_name, element.index, element.label));
        if *self.ax_fail.lock().unwrap() { return Err(PlatformError::new("元素已变化，无法按下")); }
        Ok(())
    }

    fn ax_focus(&self, target: &AppTarget, element: &AxElement) -> PlatformResult<()> {
        self.record(format!("ax_focus:{}:#{}", target.app_name, element.index));
        Ok(())
    }

    fn ax_set_text(&self, target: &AppTarget, element: &AxElement, text: &str) -> PlatformResult<()> {
        self.record(format!("ax_set_text:{}:#{}:{}", target.app_name, element.index, text));
        Ok(())
    }

    fn drive(&self, action: &DriveAction) -> PlatformResult<()> {
        let s = match action {
            DriveAction::MoveTo { x, y } => format!("drive:move:{x},{y}"),
            DriveAction::Click { x, y, button, count } => format!("drive:click:{x},{y}:{button:?}:{count}"),
            DriveAction::Drag { x1, y1, x2, y2 } => format!("drive:drag:{x1},{y1}->{x2},{y2}"),
            DriveAction::Scroll { x, y, dx, dy } => format!("drive:scroll:{x},{y}:{dx},{dy}"),
        };
        self.record(s);
        Ok(())
    }

    fn mouse_button(&self, button: MouseButton, down: bool) -> PlatformResult<()> {
        self.record(format!("mouse_button:{button:?}:{}", if down { "down" } else { "up" }));
        Ok(())
    }

    fn key(&self, keys: &[String], phase: KeyPhase) -> PlatformResult<()> {
        self.record(format!("key:{phase:?}:{}", keys.join("+")));
        Ok(())
    }

    fn background_key(&self, keys: &[String], target: &AppTarget) -> PlatformResult<()> {
        self.record(format!("bg_key:{}:{}", target.app_name, keys.join("+")));
        Ok(())
    }

    fn type_text(&self, text: &str, mode: InputMode, target: Option<&AppTarget>) -> PlatformResult<()> {
        self.record(format!("type:{mode:?}:{}:{}", target.map(|t| t.app_name.as_str()).unwrap_or("-"), text));
        Ok(())
    }

    fn click_at(&self, x: i32, y: i32, button: MouseButton, count: u8, mode: InputMode, target: Option<&AppTarget>) -> PlatformResult<()> {
        self.record(format!("click:{mode:?}:{x},{y}:{button:?}x{count}:{}", target.map(|t| t.app_name.as_str()).unwrap_or("-")));
        Ok(())
    }

    fn scroll_at(&self, x: i32, y: i32, dx: i32, dy: i32, mode: InputMode, target: Option<&AppTarget>) -> PlatformResult<()> {
        self.record(format!("scroll:{mode:?}:{x},{y}:{dx},{dy}:{}", target.map(|t| t.app_name.as_str()).unwrap_or("-")));
        Ok(())
    }

    fn clipboard_get(&self) -> PlatformResult<String> { Ok(self.clipboard.lock().unwrap().clone()) }
    fn clipboard_set(&self, text: &str) -> PlatformResult<()> { *self.clipboard.lock().unwrap() = text.to_string(); Ok(()) }
    fn ocr(&self, _frame: &Frame) -> PlatformResult<Vec<OcrLine>> { self.record("ocr"); Ok(self.ocr_lines.lock().unwrap().clone()) }
    fn permissions(&self) -> Permissions { self.perms.lock().unwrap().clone() }
    fn open_permission_settings(&self, kind: PermissionKind) -> PlatformResult<()> { self.record(format!("open_permission:{kind:?}")); Ok(()) }

    fn open_target(&self, target: &str, background: bool) -> PlatformResult<OpenedTarget> {
        self.record(format!("open:{}:{target}", if background { "bg" } else { "fg" }));
        let o = OpenedTarget { kind: "app".into(), detail: format!("已打开 {target}") };
        self.opened.lock().unwrap().push(o.clone());
        Ok(o)
    }

    fn secure_focus(&self, _target: Option<&AppTarget>) -> bool { *self.secure.lock().unwrap() }
    fn reveal_in_folder(&self, path: &str) -> PlatformResult<()> { self.record(format!("reveal:{path}")); Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_records_calls_and_pops_frames() {
        let m = MockPlatform::demo();
        let t = m.targets.lock().unwrap()[0].clone();
        m.ax_press(&t, &m.elements.lock().unwrap()[1]).unwrap();
        assert!(m.calls().iter().any(|c| c.contains("ax_press:微信:#1:发送(S)")));
        let f = m.capture(&CaptureRequest::default()).unwrap();
        assert_eq!((f.width, f.height), (1280, 720));
    }

    #[test]
    fn mock_private_capture_tag_is_recorded() {
        let m = MockPlatform::demo();
        let t = m.targets.lock().unwrap()[0].clone();
        let req = CaptureRequest { private_target: Some(t), ..Default::default() };
        m.capture(&req).unwrap();
        assert!(m.calls().iter().any(|c| c == "capture:private:微信:4321"));
    }
    #[test]
    fn target_behind_self_skips_own_pid() {
        let m = MockPlatform::new();
        let me = AppTarget { app_name: "轻落".into(), pid: std::process::id(), start_time: 0, title: "轻落".into(), window_id: Some(9), exe: None };
        let other = AppTarget { app_name: "微信".into(), pid: 4321, start_time: 0, title: "微信".into(), window_id: Some(1), exe: None };
        *m.targets.lock().unwrap() = vec![me, other];
        let t = m.target_behind_self().unwrap().unwrap();
        assert_eq!(t.app_name, "微信");
    }
}
