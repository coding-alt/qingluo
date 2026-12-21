import { create } from "zustand";
import { api, onCoreEvent } from "./api";
import type {
  AppConfig, AppNote, AppTarget, Bootstrap, CompanionState, ConfirmRequest, CoreEvent, DrawOp, MemoryItem, Mode,
  Permissions, PlannerView, ProviderPresetView, Routine, SpeechModelStatus, Task, StepRecord, ControlInfo,
} from "./types";

export type PageKey = "home" | "history" | "settings";

export interface Notice {
  id: number;
  level: string;
  message: string;
}

interface AppStore {
  ready: boolean;
  error: string | null;
  boot: Bootstrap | null;
  page: PageKey;
  companion: CompanionState;
  mode: Mode;
  config: AppConfig | null;
  tasks: Task[];
  activeTask: Task | null;
  lastAnswer: { taskId: string; text: string } | null;
  routines: Routine[];
  notes: AppNote[];
  memories: MemoryItem[];
  hasKeys: Record<string, boolean>;
  planner: PlannerView;
  presets: ProviderPresetView[];
  permissions: Permissions;
  targets: AppTarget[];
  speechModels: SpeechModelStatus[];
  control: ControlInfo | null;
  pendingConfirm: ConfirmRequest | null;
  liveActive: boolean;
  liveState: { state: string; detail: string | null };
  talking: boolean;
  partial: string;
  planDelta: string;
  draws: DrawOp[];
  notices: Notice[];
  historyVersion: number;
  onboarding: boolean;
  settingsSection: string;
  overlayVisible: boolean;

  init(): Promise<void>;
  refresh(): Promise<void>;
  refreshPermissions(): Promise<void>;
  applyEvent(ev: CoreEvent): void;
  setPage(page: PageKey): void;
  setSettingsSection(section: string): void;
  setOnboarding(v: boolean): void;
  setMode(mode: Mode): Promise<void>;
  updateConfig(patch: Partial<AppConfig>): Promise<void>;
  submitTask(text: string, source?: string): Promise<void>;
  stopTask(): Promise<void>;
  confirm(id: string, approved: boolean, reason?: string): Promise<void>;
  startTalk(): Promise<void>;
  stopTalk(): Promise<void>;
  toggleTalk(): Promise<void>;
  toggleLive(): Promise<void>;
  stopLive(): Promise<void>;
  refreshTasks(query?: string): Promise<void>;
  deleteTask(id: string): Promise<void>;
  saveKey(account: string, key: string): Promise<void>;
  deleteKey(account: string): Promise<void>;
  refreshRoutines(): Promise<void>;
  refreshNotes(): Promise<void>;
  refreshMemories(): Promise<void>;
  toast(level: string, message: string): void;
  dismissNotice(id: number): void;
  dismissDraw(index: number): void;
  dismissAnswer(): void;
  finishOnboarding(): Promise<void>;
}

let noticeSeq = 1;
let unlisten: (() => void) | null = null;
let initialized = false;

function mergeStep(task: Task, step: StepRecord): Task {
  const exists = task.steps.some((s) => s.id === step.id);
  const steps = exists ? task.steps.map((s) => (s.id === step.id ? step : s)) : [...task.steps, step];
  return { ...task, steps: steps.sort((a, b) => a.idx - b.idx) };
}

export const useApp = create<AppStore>((set, get) => ({
  ready: false,
  error: null,
  boot: null,
  page: "home",
  companion: "idle",
  mode: "background",
  config: null,
  tasks: [],
  activeTask: null,
  lastAnswer: null,
  routines: [],
  notes: [],
  memories: [],
  hasKeys: {},
  planner: { provider: "bailian", model: "", modelLabel: "", providerName: "", isDemo: true, vision: false },
  presets: [],
  permissions: { screen: false, accessibility: false, inputMonitoring: false, microphone: false, notes: [] },
  targets: [],
  speechModels: [],
  control: null,
  pendingConfirm: null,
  liveActive: false,
  liveState: { state: "idle", detail: null },
  talking: false,
  partial: "",
  planDelta: "",
  draws: [],
  notices: [],
  historyVersion: 0,
  onboarding: false,
  settingsSection: "models",
  overlayVisible: false,

  async init() {
    if (initialized) return;
    initialized = true;
    try {
      // Subscribe before reading the snapshot so events emitted during bootstrap are not lost.
      if (!unlisten) unlisten = await onCoreEvent((ev) => get().applyEvent(ev));
      const b = await api.bootstrap();
      const p = new URLSearchParams(window.location.search);
      set({
        ready: true, error: null, boot: b, config: b.config, mode: b.mode, companion: b.companion, activeTask: b.activeTask, tasks: b.tasks,
        routines: b.routines, notes: b.notes, memories: b.memories, presets: b.presets, permissions: b.permissions, targets: b.targets,
        control: b.control, liveActive: b.liveActive, talking: b.talking, speechModels: b.speechModels, hasKeys: b.hasKeys, planner: b.planner,
        pendingConfirm: b.pendingConfirm, onboarding: !b.config.onboardingDone && p.get("window") == null,
        partial: b.talking ? (b.partial || "") : "",
        overlayVisible: b.companion !== "idle" || b.talking || b.liveActive,
      });
    } catch (e) {
      initialized = false;
      set({ ready: true, error: String(e) });
    }
  },

  async refresh() {
    try {
      const b = await api.bootstrap();
      set({
        boot: b, config: b.config, mode: b.mode, companion: b.companion, activeTask: b.activeTask, tasks: b.tasks,
        routines: b.routines, notes: b.notes, memories: b.memories, presets: b.presets, permissions: b.permissions,
        targets: b.targets, control: b.control, liveActive: b.liveActive, talking: b.talking, speechModels: b.speechModels,
        hasKeys: b.hasKeys, planner: b.planner, pendingConfirm: b.pendingConfirm,
        partial: b.talking ? (b.partial || "") : "",
        overlayVisible: b.companion !== "idle" || b.talking || b.liveActive || !!get().lastAnswer,
      });
    } catch (e) {
      get().toast("error", `刷新失败：${e}`);
    }
  },

  async refreshPermissions() {
    try {
      const permissions = await api.permissions();
      set({ permissions });
    } catch { /* ignore */ }
  },

  applyEvent(ev) {
    const s = get();
    switch (ev.kind) {
      case "state": {
        const overlayVisible = ev.state !== "idle" || s.draws.length > 0 || s.talking || s.liveActive || !!s.lastAnswer;
        set({ companion: ev.state, overlayVisible });
        break;
      }
      case "task_updated": {
        const exists = s.tasks.some((t) => t.id === ev.task.id);
        const sameActive = s.activeTask?.id === ev.task.id;
        const prevSteps = sameActive ? s.activeTask!.steps : [];
        const merged = { ...ev.task, steps: ev.task.steps.length ? ev.task.steps : prevSteps };
        const activeFinished = !s.activeTask || ["done", "failed", "stopped"].includes(s.activeTask.status);
        const incomingRunning = !["done", "failed", "stopped"].includes(ev.task.status);
        const nextActive = sameActive ? merged : (activeFinished && incomingRunning ? merged : s.activeTask);
        set({
          tasks: exists ? s.tasks.map((t) => (t.id === ev.task.id ? merged : t)) : [merged, ...s.tasks],
          activeTask: nextActive,
          planDelta: sameActive ? "" : s.planDelta,
        });
        break;
      }
      case "step_added":
      case "step_updated": {
        const at = s.activeTask;
        if (at && at.id === ev.task_id) {
          const updated = mergeStep(at, ev.step);
          set({ activeTask: updated, tasks: s.tasks.map((t) => (t.id === updated.id ? updated : t)) });
        } else if (!at) {
          // A task was started elsewhere (CLI / MCP / routine): attach it, then fill in its real metadata.
          set({ activeTask: { id: ev.task_id, title: "", prompt: "", mode: s.mode, source: "", status: "running", createdAt: Date.now(), steps: [ev.step], routineSaved: false } });
          void api.getTask(ev.task_id).then((full) => {
            if (!full) return;
            set((st) => ({
              tasks: st.tasks.some((t) => t.id === full.id) ? st.tasks.map((t) => (t.id === full.id ? full : t)) : [full, ...st.tasks],
              activeTask: st.activeTask && st.activeTask.id === full.id ? { ...full, steps: full.steps.length >= st.activeTask.steps.length ? full.steps : st.activeTask.steps } : st.activeTask,
            }));
          }).catch(() => undefined);
        }
        break;
      }
      case "plan_delta":
        if (!s.activeTask || s.activeTask.id === ev.task_id) set({ planDelta: (s.planDelta + ev.text).slice(-1200) });
        break;
      case "confirm_request":
        set({ pendingConfirm: ev.request, companion: "paused" });
        break;
      case "confirm_resolved": {
        const cur = s.pendingConfirm;
        set({ pendingConfirm: cur && cur.id === ev.id ? null : cur });
        break;
      }
      case "say":
        if (ev.text.trim()) set({ lastAnswer: { taskId: ev.task_id, text: ev.text }, overlayVisible: true });
        break;
      case "answer":
        set({ lastAnswer: { taskId: ev.task_id, text: ev.text }, overlayVisible: true });
        break;
      case "draw":
        if (ev.op.kind === "clear") set({ draws: [] });
        else set({ draws: [...s.draws.slice(-120), ev.op], overlayVisible: true });
        break;
      case "draw_cleared":
        set({ draws: [], overlayVisible: s.companion !== "idle" || s.talking || s.liveActive || !!s.lastAnswer });
        break;
      case "task_finished": {
        const at = s.activeTask && s.activeTask.id === ev.task_id ? { ...s.activeTask, status: ev.status, summary: ev.summary } : s.activeTask;
        const finishedAnswer = ev.summary.trim();
        const sameActive = s.activeTask?.id === ev.task_id;
        const showFinished = !!finishedAnswer && (sameActive || !s.lastAnswer || s.lastAnswer.taskId === ev.task_id);
        set({
          tasks: s.tasks.map((t) => (t.id === ev.task_id ? { ...t, status: ev.status, summary: ev.summary } : t)),
          activeTask: at,
          lastAnswer: showFinished ? { taskId: ev.task_id, text: ev.summary } : s.lastAnswer,
          overlayVisible: showFinished ? true : s.overlayVisible,
          historyVersion: s.historyVersion + 1,
        });
        void api.getTask(ev.task_id).then((full) => {
          if (!full) return;
          set((st) => ({ tasks: st.tasks.some((t) => t.id === full.id) ? st.tasks.map((t) => (t.id === full.id ? full : t)) : [full, ...st.tasks], activeTask: st.activeTask && st.activeTask.id === full.id ? full : st.activeTask }));
        }).catch(() => undefined);
        break;
      }
      case "mode_changed":
        set({ mode: ev.mode, config: s.config ? { ...s.config, mode: ev.mode } : s.config });
        break;
      case "live_state": {
        const active = ev.state !== "idle" && ev.state !== "error";
        set({ liveState: { state: ev.state, detail: ev.detail }, liveActive: active, overlayVisible: active || s.companion !== "idle" || s.draws.length > 0 || !!s.lastAnswer });
        break;
      }
      case "talk_state":
        set({ talking: ev.listening, partial: ev.partial, overlayVisible: ev.listening || s.companion !== "idle" || s.draws.length > 0 || !!s.lastAnswer });
        break;
      case "transcript":
        if (!ev.partial) set({ partial: ev.text });
        break;
      case "notice":
        get().toast(ev.level, ev.message);
        break;
      case "config_changed":
        void api.bootstrap().then((b) => {
          set({ config: b.config, planner: b.planner, hasKeys: b.hasKeys, speechModels: b.speechModels, presets: b.presets, permissions: b.permissions, mode: b.mode, control: b.control });
        }).catch(() => undefined);
        break;
      default:
        break;
    }
  },

  setPage(page) { set({ page }); },
  setSettingsSection(settingsSection) { set({ settingsSection, page: "settings" }); },
  setOnboarding(onboarding) { set({ onboarding }); },

  async setMode(mode) {
    try {
      await api.setMode(mode);
      set({ mode, config: get().config ? { ...get().config!, mode } : get().config });
    } catch (e) {
      get().toast("error", String(e));
    }
  },

  async updateConfig(patch) {
    const cur = get().config;
    if (!cur) return;
    const next = { ...cur, ...patch };
    try {
      const saved = await api.setConfig(next);
      set({ config: saved, mode: saved.mode });
      // Planner/model/key state may have changed.
      const b = await api.bootstrap();
      set({ planner: b.planner, hasKeys: b.hasKeys, config: b.config, mode: b.mode });
    } catch (e) {
      get().toast("error", String(e));
      throw e;
    }
  },

  async submitTask(text, source = "text") {
    const t = text.trim();
    if (!t) return;
    if (get().activeTask && !["done", "failed", "stopped"].includes(get().activeTask!.status)) {
      get().toast("warn", "当前任务尚未结束。");
      return;
    }
    const prev = get();
    const snapshot = { lastAnswer: prev.lastAnswer, planDelta: prev.planDelta, draws: prev.draws, activeTask: prev.activeTask, overlayVisible: prev.overlayVisible };
    try {
      set({ lastAnswer: null, planDelta: "", draws: [], activeTask: null, overlayVisible: prev.companion !== "idle" || prev.talking || prev.liveActive });
      await api.submitTask(t, source);
    } catch (e) {
      set((cur) => {
        const untouched = !cur.activeTask;
        return untouched ? snapshot : {};
      });
      get().toast("error", String(e));
    }
  },

  async stopTask() {
    try { await api.stopTask(); } catch (e) { get().toast("error", String(e)); }
  },

  async confirm(id, approved, reason) {
    try { await api.confirmReply(id, approved, reason); } catch (e) { get().toast("error", String(e)); }
  },

  async startTalk() {
    try { await api.startTalk(); } catch (e) { get().toast("error", String(e)); }
  },
  async stopTalk() {
    try { await api.stopTalk(); } catch (e) { get().toast("error", String(e)); }
  },
  async toggleTalk() {
    if (get().talking) await get().stopTalk(); else await get().startTalk();
  },

  async toggleLive() {
    try {
      if (get().liveActive) await api.stopLive(); else await api.startLive();
    } catch (e) {
      get().toast("error", String(e));
    }
  },

  async stopLive() {
    try { await api.stopLive(); } catch (e) { get().toast("error", String(e)); }
  },

  async refreshTasks(query) {
    try {
      const tasks = await api.listTasks(query);
      set({ tasks });
    } catch (e) { get().toast("error", String(e)); }
  },

  async deleteTask(id) {
    try {
      await api.deleteTask(id);
      set((s) => ({
        tasks: s.tasks.filter((t) => t.id !== id),
        activeTask: s.activeTask?.id === id ? null : s.activeTask,
        historyVersion: s.historyVersion + 1,
      }));
    } catch (e) { get().toast("error", String(e)); throw e; }
  },

  async saveKey(account, key) {
    try {
      await api.saveApiKey(account, key);
      const b = await api.bootstrap();
      set({ hasKeys: b.hasKeys, planner: b.planner });
    } catch (e) {
      get().toast("error", String(e));
      throw e;
    }
  },
  async deleteKey(account) {
    try {
      await api.deleteApiKey(account);
      const b = await api.bootstrap();
      set({ hasKeys: b.hasKeys, planner: b.planner });
    } catch (e) { get().toast("error", String(e)); }
  },

  async refreshRoutines() {
    try { set({ routines: await api.listRoutines() }); } catch (e) { get().toast("error", String(e)); }
  },
  async refreshNotes() {
    try { set({ notes: await api.listAppNotes() }); } catch (e) { get().toast("error", String(e)); }
  },
  async refreshMemories() {
    try { set({ memories: await api.listMemories() }); } catch (e) { get().toast("error", String(e)); }
  },

  toast(level, message) {
    const id = noticeSeq++;
    set({ notices: [...get().notices.slice(-3), { id, level, message }] });
    window.setTimeout(() => get().dismissNotice(id), level === "error" ? 6500 : 4200);
  },
  dismissNotice(id) {
    set({ notices: get().notices.filter((n) => n.id !== id) });
  },
  dismissDraw(index) {
    const s = get();
    const draws = s.draws.filter((_, i) => i !== index);
    set({ draws, overlayVisible: s.companion !== "idle" || s.talking || s.liveActive || !!s.lastAnswer || draws.length > 0 });
  },
  dismissAnswer() {
    const s = get();
    set({ lastAnswer: null, overlayVisible: s.companion !== "idle" || s.talking || s.liveActive || s.draws.length > 0 });
  },

  async finishOnboarding() {
    try {
      const cfg = await api.completeOnboarding();
      set({ onboarding: false, config: cfg });
      const b = await api.bootstrap();
      set({ planner: b.planner, hasKeys: b.hasKeys, config: b.config, mode: b.mode });
    } catch (e) { get().toast("error", String(e)); }
  },
}));
