use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum OsKind {
    #[default]
    MacOs,
    Windows,
}

impl OsKind {
    pub fn current() -> Self {
        if cfg!(target_os = "windows") { OsKind::Windows } else { OsKind::MacOs }
    }
    pub fn modifier_label(&self) -> &'static str {
        match self { OsKind::MacOs => "⌘", OsKind::Windows => "Ctrl" }
    }
    pub fn primary_mod(&self) -> &'static str {
        match self { OsKind::MacOs => "cmd", OsKind::Windows => "ctrl" }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    DryRun,
    #[default]
    Background,
    Drive,
    Guide,
}

impl Mode {
    pub fn label(&self) -> &'static str {
        match self {
            Mode::DryRun => "预演",
            Mode::Background => "后台",
            Mode::Drive => "接管",
            Mode::Guide => "教学",
        }
    }
    pub fn description(&self) -> &'static str {
        match self {
            Mode::DryRun => "只规划步骤并在屏幕上提示位置，不点击、不输入。",
            Mode::Background => "在目标应用里完成操作，鼠标指针保持不动，你可以继续忙别的。",
            Mode::Drive => "像人一样使用真实的鼠标和键盘；你一动键鼠就立即接管。",
            Mode::Guide => "只讲解、指向、画圈和标注，绝不替你操作。",
        }
    }
    /// Whether the mode may post input at all.
    pub fn may_act(&self) -> bool { !matches!(self, Mode::Guide) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum MouseButton {
    #[default]
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InputMode {
    DryRun,
    Background,
    Drive,
}

impl From<Mode> for InputMode {
    fn from(m: Mode) -> Self {
        match m {
            Mode::DryRun => InputMode::DryRun,
            Mode::Background => InputMode::Background,
            Mode::Drive => InputMode::Drive,
            Mode::Guide => InputMode::DryRun,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppTarget {
    pub app_name: String,
    pub pid: u32,
    #[serde(default)]
    pub start_time: u64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub window_id: Option<u64>,
    #[serde(default)]
    pub exe: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AxElement {
    pub index: u32,
    pub role: String,
    pub label: String,
    #[serde(default)]
    pub value: Option<String>,
    /// Screen physical pixels: x, y, w, h.
    #[serde(default)]
    pub frame: Option<[f64; 4]>,
    #[serde(default)]
    pub secure: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub fingerprint: String,
}

fn default_true() -> bool { true }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DisplayInfo {
    pub id: u32,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    pub primary: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub captured_at_ms: i64,
    pub display_origin: [i32; 2],
    pub display_size: [u32; 2],
    pub scale_factor: f64,
    #[serde(default)]
    pub target: Option<AppTarget>,
    #[serde(default = "default_mime")]
    pub mime: String,
}

fn default_mime() -> String { "image/jpeg".into() }

impl Frame {
    pub fn b64(&self) -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(&self.jpeg)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrLine {
    pub text: String,
    pub confidence: f32,
    /// Frame pixels: x, y, w, h.
    pub bbox: [i32; 4],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CaptureRequest {
    #[serde(default)]
    pub display: Option<u32>,
    #[serde(default)]
    pub private_target: Option<AppTarget>,
    #[serde(default = "default_max_edge")]
    pub max_edge: u32,
    #[serde(default = "default_quality")]
    pub jpeg_quality: u8,
    #[serde(default = "default_true")]
    pub exclude_overlay: bool,
}

fn default_max_edge() -> u32 { 1280 }
fn default_quality() -> u8 { 72 }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Permissions {
    pub screen: bool,
    pub accessibility: bool,
    pub input_monitoring: bool,
    pub microphone: bool,
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionKind {
    Screen,
    Accessibility,
    InputMonitoring,
    Microphone,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInput {
    pub kind: String,
    pub at_ms: i64,
    #[serde(default)]
    pub agent: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DriveAction {
    MoveTo { x: i32, y: i32 },
    Click { x: i32, y: i32, button: MouseButton, count: u8 },
    Drag { x1: i32, y1: i32, x2: i32, y2: i32 },
    Scroll { x: i32, y: i32, dx: i32, dy: i32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeyPhase {
    Press,
    Down,
    Up,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedTarget {
    pub kind: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformError(pub String);

impl std::fmt::Display for PlatformError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "{}", self.0) }
}
impl std::error::Error for PlatformError {}

impl PlatformError {
    pub fn new(msg: impl Into<String>) -> Self { PlatformError(msg.into()) }
}

pub type PlatformResult<T> = Result<T, PlatformError>;
