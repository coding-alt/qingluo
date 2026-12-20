// Types mirroring the Rust core's JSON (serde camelCase structs, snake_case tagged events).

export type Mode = "dry-run" | "background" | "drive" | "guide";
export type CompanionState = "idle" | "listening" | "thinking" | "working" | "paused" | "error" | "done";
export type TaskStatus = "pending" | "running" | "waiting-confirm" | "done" | "stopped" | "failed";
export type StepKind = "info" | "plan" | "command" | "confirm" | "say" | "answer" | "transcript";
export type StepStatus = "pending" | "running" | "done" | "failed" | "skipped" | "cancelled";
export type OsKind = "macos" | "windows";

export interface StepRecord {
  id: number;
  taskId: string;
  idx: number;
  kind: StepKind;
  text: string;
  detail?: string | null;
  status: StepStatus;
  startedAt?: number | null;
  durationMs?: number | null;
  observedVia?: string | null;
}

export interface Task {
  id: string;
  title: string;
  prompt: string;
  mode: Mode;
  source: string;
  targetApp?: string | null;
  status: TaskStatus;
  summary?: string | null;
  createdAt: number;
  finishedAt?: number | null;
  durationMs?: number | null;
  steps: StepRecord[];
  routineSaved: boolean;
}

export type RoutineStep =
  | { type: "click_label"; label: string }
  | { type: "type_into"; role?: string | null; label?: string | null; text: string }
  | { type: "press_key"; keys: string[] }
  | { type: "open"; target: string }
  | { type: "plan"; hint: string };

export interface Routine {
  id: string;
  name: string;
  prompt: string;
  targetApp?: string | null;
  steps: RoutineStep[];
  enabled: boolean;
  createdAt: number;
  updatedAt: number;
}

export interface AppNote {
  appKey: string;
  appName: string;
  content: string;
  position: number;
}

export interface MemoryItem {
  id: number;
  content: string;
  createdAt: number;
}

export interface ConfirmRequest {
  id: string;
  taskId: string;
  title: string;
  detail: string;
  category: string;
  expiresAtMs: number;
  anchor?: [number, number] | null;
}

export interface DrawOp {
  kind: string;
  x?: number;
  y?: number;
  w?: number;
  h?: number;
  r?: number;
  x1?: number;
  y1?: number;
  x2?: number;
  y2?: number;
  text?: string;
  label?: string | null;
  element?: number | null;
  k?: number;
  points?: [number, number][];
  describe?: string | null;
}

export type ModelProtocol = "auto" | "openai_chat" | "openai_responses" | "anthropic";

export interface ProviderConfig {
  provider: string;
  baseUrl: string;
  model: string;
  keyAccount: string;
  extraHeaders: Record<string, string>;
  visionOverride?: boolean | null;
  protocol?: ModelProtocol;
}

export interface SttConfig {
  engine: "apple" | "cloud";
  provider: string;
  baseUrl: string;
  model: string;
  keyAccount: string;
  language: string;
  hotwords: string[];
}

export interface TtsConfig {
  engine: "edge" | "mac" | "cloud" | "off";
  enabled: boolean;
  provider: string;
  baseUrl: string;
  model: string;
  keyAccount: string;
  /** 云端 API 音色（旧配置兼容） */
  voice: string;
  /** Edge-TTS 音色 */
  edgeVoice: string;
  /** macOS 系统语音，留空自动中文音色 */
  macVoice: string;
  speed: number;
}

export interface LiveConfig {
  silenceMs: number;
}

export interface EdgeVoiceInfo {
  id: string;
  label: string;
  note: string;
}

export interface SystemVoiceInfo {
  id: string;
  name: string;
  lang: string;
}

export interface VoiceCatalog {
  edge: EdgeVoiceInfo[];
  system: SystemVoiceInfo[];
}

export interface AppConfig {
  theme: "system" | "light" | "dark";
  seed: "blue" | "green" | "purple" | "orange";
  autostart: boolean;
  shortcut: string;
  talkStyle: "hold" | "tap";
  mode: Mode;
  confirmations: boolean;
  confirmTimeoutS: number;
  driveAllowed: boolean;
  pointerTolerance: "normal" | "assistive";
  privacyMode: "whole" | "private";
  privateApp?: string | null;
  showCompanion: boolean;
  drawVisible: boolean;
  planner: ProviderConfig;
  decider: { mode: "local" | "llm"; provider: ProviderConfig };
  stt: SttConfig;
  tts: TtsConfig;
  live: LiveConfig;
  grounder?: ProviderConfig | null;
  appNotesEnabled: boolean;
  memoryEnabled: boolean;
  updateUrl: string;
  onboardingDone: boolean;
  disclosureAcceptedAt?: number | null;
  maxTurns: number;
  maxSeconds: number;
  captureMaxEdge: number;
  heartbeatS: number;
  firstRun: boolean;
}

export interface ModelInfo {
  id: string;
  label: string;
  vision: boolean;
}

export interface ProviderPresetView {
  id: string;
  name: string;
  short: string;
  region: "cn" | "overseas" | "local" | "custom";
  regionLabel: string;
  baseUrl: string;
  keyUrl: string;
  note: string;
  needsKey: boolean;
  color: string;
  models: ModelInfo[];
}

export interface Permissions {
  screen: boolean;
  accessibility: boolean;
  inputMonitoring: boolean;
  microphone: boolean;
  notes: string[];
}

export interface AppTarget {
  app_name?: string;
  appName?: string;
  pid: number;
  title: string;
  [k: string]: unknown;
}

export interface SpeechModelStatus {
  id: string;
  label: string;
  filename: string;
  url: string;
  sizeMb: number;
  note: string;
  installed: boolean;
  path?: string | null;
  installedBytes?: number | null;
}

export interface PlannerView {
  provider: string;
  model: string;
  modelLabel: string;
  providerName: string;
  isDemo: boolean;
  vision: boolean;
}

export interface ControlInfo {
  port: number;
  token: string;
  pid: number;
}

export interface Bootstrap {
  version: string;
  os: OsKind;
  arch: string;
  dataDir: string;
  config: AppConfig;
  mode: Mode;
  companion: CompanionState;
  activeTask: Task | null;
  tasks: Task[];
  routines: Routine[];
  notes: AppNote[];
  memories: MemoryItem[];
  presets: ProviderPresetView[];
  permissions: Permissions;
  targets: AppTarget[];
  control: ControlInfo | null;
  liveActive: boolean;
  talking: boolean;
  partial?: string;
  speechModels: SpeechModelStatus[];
  hasKeys: Record<string, boolean>;
  planner: PlannerView;
  pendingConfirm: ConfirmRequest | null;
  shortcutError: string | null;
}

export interface ExportSummary {
  path: string;
  files: string[];
  bytes: number;
  exportedAt: number;
}

export interface UpdateCheck {
  available: boolean;
  current: string;
  latest: string;
  notes: string;
  url?: string | null;
  sha256?: string | null;
}

export type CoreEvent =
  | { kind: "state"; state: CompanionState }
  | { kind: "transcript"; task_id: string | null; text: string; partial: boolean; source: string }
  | { kind: "task_updated"; task: Task }
  | { kind: "step_added"; task_id: string; step: StepRecord }
  | { kind: "step_updated"; task_id: string; step: StepRecord }
  | { kind: "plan_delta"; task_id: string; text: string }
  | { kind: "command_parsed"; task_id: string; index: number; line: string }
  | { kind: "confirm_request"; request: ConfirmRequest }
  | { kind: "confirm_resolved"; id: string; approved: boolean; reason: string }
  | { kind: "draw"; task_id: string | null; op: DrawOp }
  | { kind: "draw_cleared" }
  | { kind: "say"; task_id: string; text: string }
  | { kind: "answer"; task_id: string; text: string }
  | { kind: "task_finished"; task_id: string; status: TaskStatus; summary: string }
  | { kind: "mode_changed"; mode: Mode }
  | { kind: "live_state"; state: string; detail: string | null }
  | { kind: "notice"; level: string; message: string }
  | { kind: "speak"; text: string }
  | { kind: "talk_state"; listening: boolean; partial: string }
  | { kind: "config_changed" };

export const MODE_LABEL: Record<Mode, string> = {
  "dry-run": "预演",
  background: "后台",
  drive: "接管",
  guide: "教学",
};

export const MODE_DESC: Record<Mode, string> = {
  "dry-run": "只看不做",
  background: "自动操作，不抢鼠标",
  drive: "使用真实鼠标键盘",
  guide: "只讲解，不操作",
};

export const STATE_LABEL: Record<CompanionState, string> = {
  idle: "待命",
  listening: "聆听中",
  thinking: "思考中",
  working: "执行中",
  paused: "等待确认",
  error: "出错了",
  done: "已完成",
};

export const STATUS_LABEL: Record<TaskStatus, string> = {
  pending: "等待中",
  running: "执行中",
  "waiting-confirm": "等待确认",
  done: "已完成",
  stopped: "已停止",
  failed: "失败",
};
