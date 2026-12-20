import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen as tauriListen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import * as mock from "./mock";
import type {
  AppConfig, AppNote, AppTarget, Bootstrap, ConfirmRequest, CoreEvent, ExportSummary, MemoryItem, ModelInfo,
  Permissions, Routine, SpeechModelStatus, Task, UpdateCheck, VoiceCatalog,
} from "./types";

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export type WindowLabel = "main" | "overlay" | "confirm";

export function windowLabel(): WindowLabel {
  if (isTauri) {
    try {
      const l = getCurrentWindow().label;
      if (l === "overlay" || l === "confirm") return l;
      return "main";
    } catch {
      return "main";
    }
  }
  const p = new URLSearchParams(window.location.search).get("window");
  return p === "overlay" || p === "confirm" ? p : "main";
}

export async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (isTauri) return tauriInvoke<T>(cmd, args);
  return mock.mockInvoke<T>(cmd, args);
}

export async function onCoreEvent(cb: (ev: CoreEvent) => void): Promise<() => void> {
  if (isTauri) {
    // Rust 内核的 CoreEvent 用 #[serde(tag = "type")] 序列化，前端统一用 `kind` 字段分发
    //（浏览器模拟层 mock.ts 直接产出 `kind`）。在真实应用里统一补齐，否则所有内核事件都会被忽略。
    const un = await tauriListen<Record<string, unknown>>("core-event", (e) => {
      const p = e.payload || {};
      const ev = p.kind === undefined && typeof p.type === "string" ? { ...p, kind: p.type } : p;
      cb(ev as unknown as CoreEvent);
    });
    return un;
  }
  return mock.mockListen("core-event", (p) => cb(p as CoreEvent));
}

export async function onEvent<T>(name: string, cb: (payload: T) => void): Promise<() => void> {
  if (isTauri) {
    const un = await tauriListen<T>(name, (e) => cb(e.payload));
    return un;
  }
  return mock.mockListen(name, (p) => cb(p as T));
}

export async function hideWindow() {
  if (isTauri) {
    try { await getCurrentWindow().hide(); } catch { /* ignore */ }
  }
}

export async function showWindow() {
  if (isTauri) {
    try { await getCurrentWindow().show(); } catch { /* ignore */ }
  }
}

/// 把悬浮层中可点击的提示卡区域（窗口内 CSS 像素 [x,y,w,h]）同步给 Rust；
/// 悬浮层其余区域保持鼠标穿透，只有光标移到这些区域上时才能点击关闭按钮。
export async function setOverlayHitRects(rects: number[][]) {
  if (isTauri) {
    try { await invoke("set_overlay_hit_rects", { rects }); } catch { /* ignore */ }
  }
}

export async function minimizeMain() { if (isTauri) await getCurrentWindow().minimize(); }
export async function toggleMaximizeMain() { if (isTauri) await getCurrentWindow().toggleMaximize(); }
export async function closeMain() { if (isTauri) await getCurrentWindow().close(); }
export async function openExternal(url: string) {
  if (!url) return;
  if (isTauri) {
    try {
      const { openUrl } = await import("@tauri-apps/plugin-opener");
      await openUrl(url);
      return;
    } catch { /* fall through */ }
  }
  window.open(url, "_blank", "noopener,noreferrer");
}
export async function pickSavePath(defaultName: string): Promise<string | null> {
  if (!isTauri) return `~/Downloads/${defaultName}`;
  try {
    const { save } = await import("@tauri-apps/plugin-dialog");
    const path = await save({ defaultPath: defaultName, filters: [{ name: "ZIP 压缩包", extensions: ["zip"] }] });
    return path || null;
  } catch {
    return null;
  }
}

export const api = {
  bootstrap: () => invoke<Bootstrap>("bootstrap"),
  setConfig: (config: AppConfig) => invoke<AppConfig>("set_config", { config }),
  saveApiKey: (account: string, key: string) => invoke<void>("save_api_key", { account, key }),
  deleteApiKey: (account: string) => invoke<void>("delete_api_key", { account }),
  testProvider: (provider: string, baseUrl: string, model: string, key?: string | null, extraHeaders: Record<string, string> = {}, protocol = "auto") =>
    invoke<string>("test_provider", { provider, baseUrl, model, key: key || null, extraHeaders, protocol }),
  listModels: (provider: string, baseUrl: string, key?: string | null, protocol = "auto") =>
    invoke<[ModelInfo[], string | null]>("list_models", { provider, baseUrl, key: key || null, protocol }),
  submitTask: (text: string, source = "text") => invoke<Task>("submit_task", { text, source }),
  stopTask: () => invoke<void>("stop_task"),
  setMode: (mode: AppConfig["mode"]) => invoke<void>("set_mode", { mode }),
  confirmReply: (id: string, approved: boolean, reason?: string) => invoke<boolean>("confirm_reply", { id, approved, reason: reason ?? null }),
  pendingConfirm: () => invoke<ConfirmRequest | null>("pending_confirm"),
  startTalk: () => invoke<void>("start_talk"),
  stopTalk: () => invoke<void>("stop_talk"),
  stopSpeaking: () => invoke<void>("stop_speaking"),
  ttsPreview: (text: string) => invoke<void>("tts_preview", { text }),
  voiceCatalog: () => invoke<VoiceCatalog>("voice_catalog"),
  startLive: () => invoke<void>("start_live"),
  stopLive: () => invoke<void>("stop_live"),
  listTasks: (query?: string) => invoke<Task[]>("list_tasks", { query: query ?? null }),
  getTask: (id: string) => invoke<Task | null>("get_task", { id }),
  deleteTask: (id: string) => invoke<void>("delete_task", { id }),
  saveRoutineFromTask: (taskId: string, name: string) => invoke<Routine>("save_routine_from_task", { taskId, name }),
  listRoutines: () => invoke<Routine[]>("list_routines"),
  updateRoutine: (routine: Routine) => invoke<Routine>("update_routine", { routine }),
  deleteRoutine: (id: string) => invoke<void>("delete_routine", { id }),
  runRoutine: (id: string) => invoke<Task>("run_routine", { id }),
  listAppNotes: () => invoke<AppNote[]>("list_app_notes"),
  addAppNote: (appKey: string, appName: string, content: string) => invoke<AppNote>("add_app_note", { appKey, appName, content }),
  deleteAppNote: (appKey: string, content: string) => invoke<void>("delete_app_note", { appKey, content }),
  listMemories: () => invoke<MemoryItem[]>("list_memories"),
  addMemory: (content: string) => invoke<MemoryItem>("add_memory", { content }),
  deleteMemory: (id: number) => invoke<void>("delete_memory", { id }),
  listTargets: () => invoke<AppTarget[]>("list_targets"),
  permissions: () => invoke<Permissions>("permissions"),
  openPermission: (kind: "screen" | "accessibility" | "input-monitoring" | "microphone") => invoke<Permissions>("open_permission", { kind }),
  acceptDisclosure: () => invoke<AppConfig>("accept_disclosure"),
  completeOnboarding: () => invoke<AppConfig>("complete_onboarding"),
  exportData: (path?: string | null) => invoke<ExportSummary>("export_data", { path: path ?? null }),
  deleteAllData: () => invoke<void>("delete_all_data"),
  checkUpdate: (url?: string | null) => invoke<UpdateCheck>("check_update", { url: url ?? null }),
  controlInfo: () => invoke<Bootstrap["control"]>("control_info"),
  speechModels: () => invoke<SpeechModelStatus[]>("speech_models"),
  installSpeechModel: (id: string) => invoke<SpeechModelStatus>("install_speech_model", { id }),
  removeSpeechModel: (id: string) => invoke<void>("remove_speech_model", { id }),
  curated: (provider: string) => invoke<ModelInfo[]>("curated", { provider }),
};
