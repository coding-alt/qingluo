use serde::{Deserialize, Serialize};

pub use qingluo_platform::{
    AppTarget, AxElement, CaptureRequest, DisplayInfo, DriveAction, Frame, InputMode, KeyPhase, Mode,
    MouseButton, OcrLine, OpenedTarget, OsKind, PermissionKind, Permissions, PlatformError, PlatformResult,
    UserInput,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum TaskStatus {
    #[default]
    Pending,
    Running,
    WaitingConfirm,
    Done,
    Stopped,
    Failed,
}

impl TaskStatus {
    pub fn is_terminal(&self) -> bool {
        matches!(self, TaskStatus::Done | TaskStatus::Stopped | TaskStatus::Failed)
    }
    pub fn label(&self) -> &'static str {
        match self {
            TaskStatus::Pending => "等待中",
            TaskStatus::Running => "执行中",
            TaskStatus::WaitingConfirm => "等待确认",
            TaskStatus::Done => "已完成",
            TaskStatus::Stopped => "已停止",
            TaskStatus::Failed => "失败",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum StepKind {
    #[default]
    Info,
    Plan,
    Command,
    Confirm,
    Say,
    Answer,
    Transcript,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum StepStatus {
    #[default]
    Pending,
    Running,
    Done,
    Failed,
    Skipped,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub title: String,
    pub prompt: String,
    pub mode: Mode,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub target_app: Option<String>,
    pub status: TaskStatus,
    #[serde(default)]
    pub summary: Option<String>,
    pub created_at: i64,
    #[serde(default)]
    pub finished_at: Option<i64>,
    #[serde(default)]
    pub duration_ms: Option<i64>,
    #[serde(default)]
    pub steps: Vec<StepRecord>,
    #[serde(default)]
    pub routine_saved: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StepRecord {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub task_id: String,
    pub idx: i32,
    pub kind: StepKind,
    pub text: String,
    #[serde(default)]
    pub detail: Option<String>,
    pub status: StepStatus,
    #[serde(default)]
    pub started_at: Option<i64>,
    #[serde(default)]
    pub duration_ms: Option<i64>,
    #[serde(default)]
    pub observed_via: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum CompanionState {
    #[default]
    Idle,
    Listening,
    Thinking,
    Working,
    Paused,
    Error,
    Done,
}

impl CompanionState {
    pub fn label(&self) -> &'static str {
        match self {
            CompanionState::Idle => "待命",
            CompanionState::Listening => "聆听中",
            CompanionState::Thinking => "思考中",
            CompanionState::Working => "执行中",
            CompanionState::Paused => "等待确认",
            CompanionState::Error => "出错了",
            CompanionState::Done => "已完成",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DrawOp {
    #[serde(rename = "box")]
    Box { x: f64, y: f64, w: f64, h: f64, #[serde(default)] label: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] element: Option<u32> },
    Circle { x: f64, y: f64, r: f64, #[serde(default)] label: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] element: Option<u32> },
    Ellipse { x: f64, y: f64, w: f64, h: f64, #[serde(default)] label: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] element: Option<u32> },
    Line { x1: f64, y1: f64, x2: f64, y2: f64 },
    Arrow { x1: f64, y1: f64, x2: f64, y2: f64, #[serde(default)] label: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] element: Option<u32> },
    Stroke { points: Vec<[f64; 2]> },
    Step { k: u32, x: f64, y: f64, #[serde(default)] label: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] element: Option<u32> },
    Label { x: f64, y: f64, text: String, #[serde(default, skip_serializing_if = "Option::is_none")] element: Option<u32> },
    Card { x: f64, y: f64, text: String, #[serde(default, skip_serializing_if = "Option::is_none")] element: Option<u32> },
    Point { x: f64, y: f64, #[serde(default)] label: Option<String>, #[serde(default)] describe: Option<String> },
    Clear,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmRequest {
    pub id: String,
    pub task_id: String,
    pub title: String,
    pub detail: String,
    pub category: String,
    pub expires_at_ms: i64,
    /// Frame pixel coordinates of the thing being confirmed, used to place the pill.
    #[serde(default)]
    pub anchor: Option<[f64; 2]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Routine {
    pub id: String,
    pub name: String,
    pub prompt: String,
    #[serde(default)]
    pub target_app: Option<String>,
    /// Opaque JSON array of routine steps.
    #[serde(default)]
    pub steps: Vec<RoutineStep>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
}

fn default_true() -> bool { true }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RoutineStep {
    /// Click (or invoke) an element by its accessible label / visible text.
    ClickLabel { label: String },
    /// Type text into the focused field (or element matching role/label).
    TypeInto { role: Option<String>, label: Option<String>, text: String },
    /// Press a key combination such as "enter" or "ctrl+s".
    PressKey { keys: Vec<String> },
    /// Open an app, folder or URL.
    Open { target: String },
    /// Hand control back to the planner with the original request and progress.
    Plan { hint: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppNote {
    pub app_key: String,
    pub app_name: String,
    pub content: String,
    pub position: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryItem {
    pub id: i64,
    pub content: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CoreEvent {
    State { state: CompanionState },
    Transcript { task_id: Option<String>, text: String, partial: bool, source: String },
    TaskUpdated { task: Task },
    StepAdded { task_id: String, step: StepRecord },
    StepUpdated { task_id: String, step: StepRecord },
    PlanDelta { task_id: String, text: String },
    CommandParsed { task_id: String, index: u32, line: String },
    ConfirmRequest { request: ConfirmRequest },
    ConfirmResolved { id: String, approved: bool, reason: String },
    Draw { task_id: Option<String>, op: DrawOp },
    DrawCleared,
    Say { task_id: String, text: String },
    Answer { task_id: String, text: String },
    TaskFinished { task_id: String, status: TaskStatus, summary: String },
    ModeChanged { mode: Mode },
    LiveState { state: String, detail: Option<String> },
    Notice { level: String, message: String },
    Speak { text: String },
    TalkState { listening: bool, partial: String },
    ConfigChanged,
}
