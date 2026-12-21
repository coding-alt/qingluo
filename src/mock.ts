// Browser-only mock of the Tauri IPC layer: lets the UI run (and be screenshot-tested)
// in a plain browser without the Rust shell. Never used inside Tauri.
import type {
  AppConfig, AppNote, AppTarget, Bootstrap, ConfirmRequest, CoreEvent, MemoryItem, ModelInfo, Permissions,
  ProviderPresetView, Routine, SpeechModelStatus, StepRecord, Task, UpdateCheck, ExportSummary,
} from "./types";

const listeners = new Map<string, Set<(payload: unknown) => void>>();

export function mockListen(name: string, cb: (payload: unknown) => void): () => void {
  if (!listeners.has(name)) listeners.set(name, new Set());
  listeners.get(name)!.add(cb);
  return () => listeners.get(name)?.delete(cb);
}

function emit(ev: CoreEvent) {
  for (const cb of listeners.get("core-event") || []) cb(ev);
}

function emitNamed(name: string, payload: unknown) {
  for (const cb of listeners.get(name) || []) cb(payload);
}

const now = Date.now();

const PRESETS: ProviderPresetView[] = [
  { id: "volcengine", name: "火山方舟 · 豆包", short: "火山", region: "cn", regionLabel: "国内服务", baseUrl: "https://ark.cn-beijing.volces.com/api/v3", keyUrl: "https://console.volcengine.com/ark", note: "在火山方舟控制台创建 API Key；模型名也可填推理接入点 ID（ep-…）。", needsKey: true, color: "#3370FF", models: [{ id: "doubao-seed-1-6-vision-250815", label: "豆包 Seed 1.6 视觉", vision: true }, { id: "doubao-seed-1-6-250615", label: "豆包 Seed 1.6", vision: true }, { id: "doubao-1-5-vision-pro-32k", label: "豆包 1.5 视觉 Pro", vision: true }] },
  { id: "bailian", name: "阿里云百炼 · 通义千问", short: "百炼", region: "cn", regionLabel: "国内服务", baseUrl: "https://dashscope.aliyuncs.com/compatible-mode/v1", keyUrl: "https://bailian.console.aliyun.com/", note: "一个百炼 Key 可同时用于通义千问、Fun-ASR 转写、CosyVoice 播报与 Qwen-Omni 实时模式。", needsKey: true, color: "#615CED", models: [{ id: "qwen3-vl-plus", label: "通义千问 VL Plus（视觉）", vision: true }, { id: "qwen3-vl-max", label: "通义千问 VL Max（视觉）", vision: true }, { id: "qwen-plus", label: "通义千问 Plus", vision: false }, { id: "qwen-max", label: "通义千问 Max", vision: false }] },
  { id: "tencent", name: "腾讯混元", short: "混元", region: "cn", regionLabel: "国内服务", baseUrl: "https://api.hunyuan.cloud.tencent.com/v1", keyUrl: "https://console.cloud.tencent.com/hunyuan", note: "在腾讯云控制台开通混元后创建 API Key。", needsKey: true, color: "#0052D9", models: [{ id: "hunyuan-vision", label: "混元视觉", vision: true }, { id: "hunyuan-turbos-latest", label: "混元 Turbo S", vision: false }] },
  { id: "deepseek", name: "DeepSeek 深度求索", short: "DS", region: "cn", regionLabel: "国内服务", baseUrl: "https://api.deepseek.com/v1", keyUrl: "https://platform.deepseek.com/api_keys", note: "DeepSeek 官方模型为纯文本：选它时轻落用 OCR 文本 + 元素树规划，看不到截图，定位精度会下降。", needsKey: true, color: "#4D6BFE", models: [{ id: "deepseek-chat", label: "DeepSeek Chat", vision: false }, { id: "deepseek-reasoner", label: "DeepSeek Reasoner", vision: false }] },
  { id: "zhipu", name: "智谱 GLM", short: "智谱", region: "cn", regionLabel: "国内服务", baseUrl: "https://open.bigmodel.cn/api/paas/v4", keyUrl: "https://open.bigmodel.cn/usercenter/apikeys", note: "在智谱开放平台创建 API Key。", needsKey: true, color: "#3859FF", models: [{ id: "glm-4.5v", label: "GLM-4.5V（视觉）", vision: true }, { id: "glm-4.5", label: "GLM-4.5", vision: false }] },
  { id: "minimax", name: "MiniMax 稀宇", short: "MiniMax", region: "cn", regionLabel: "国内服务", baseUrl: "https://api.minimaxi.com/v1", keyUrl: "https://platform.minimaxi.com/", note: "在 MiniMax 开放平台创建接口密钥。", needsKey: true, color: "#E2166B", models: [{ id: "MiniMax-M2", label: "MiniMax M2", vision: false }, { id: "MiniMax-VL-01", label: "MiniMax VL 01（视觉）", vision: true }] },
  { id: "kimi", name: "Kimi 月之暗面", short: "Kimi", region: "cn", regionLabel: "国内服务", baseUrl: "https://api.moonshot.cn/v1", keyUrl: "https://platform.moonshot.cn/console/api-keys", note: "在 Moonshot 开放平台创建 API Key。", needsKey: true, color: "#111827", models: [{ id: "kimi-latest", label: "Kimi Latest（视觉）", vision: true }, { id: "moonshot-v1-32k", label: "Moonshot 32K", vision: false }] },
  { id: "siliconflow", name: "硅基流动 SiliconFlow", short: "硅基", region: "cn", regionLabel: "国内服务", baseUrl: "https://api.siliconflow.cn/v1", keyUrl: "https://cloud.siliconflow.cn/account/ak", note: "硅基流动同时提供 SenseVoice 转写与 CosyVoice 播报，可一个 Key 打通规划与语音。", needsKey: true, color: "#7C3AED", models: [{ id: "Qwen/Qwen2.5-VL-72B-Instruct", label: "Qwen2.5-VL 72B（视觉）", vision: true }, { id: "deepseek-ai/DeepSeek-V3", label: "DeepSeek V3", vision: false }] },
  { id: "qianfan", name: "百度千帆 · 文心", short: "千帆", region: "cn", regionLabel: "国内服务", baseUrl: "https://qianfan.baidubce.com/v2", keyUrl: "https://console.bce.baidu.com/qianfan/", note: "在百度智能云千帆控制台创建 API Key。", needsKey: true, color: "#2932E1", models: [{ id: "ernie-4.5-turbo-vl", label: "文心 4.5 Turbo VL（视觉）", vision: true }, { id: "ernie-4.5-turbo-128k", label: "文心 4.5 Turbo", vision: false }] },
  { id: "custom", name: "自定义（OpenAI 兼容）", short: "自定义", region: "custom", regionLabel: "自定义", baseUrl: "", keyUrl: "", note: "填写任意 OpenAI 兼容服务的 Base URL、模型名与 API Key；Key 可留空（例如本机服务）。", needsKey: false, color: "#5F6368", models: [] },
  { id: "ollama", name: "Ollama（本机）", short: "Ollama", region: "local", regionLabel: "本机运行", baseUrl: "http://127.0.0.1:11434/v1", keyUrl: "https://ollama.com/download", note: "需要先在本机安装并拉取带视觉能力的模型，例如 qwen2.5vl。", needsKey: false, color: "#111827", models: [{ id: "qwen2.5vl", label: "Qwen2.5-VL（本机）", vision: true }] },
  { id: "openai", name: "OpenAI", short: "OpenAI", region: "overseas", regionLabel: "海外服务（数据出境）", baseUrl: "https://api.openai.com/v1", keyUrl: "https://platform.openai.com/api-keys", note: "海外服务：屏幕与文本将出境发送到 OpenAI，需要你单独确认，且中国大陆网络通常无法直连。", needsKey: true, color: "#10A37F", models: [{ id: "gpt-4.1", label: "GPT-4.1", vision: true }] },
  { id: "demo", name: "离线演示模型", short: "演示", region: "local", regionLabel: "本机运行", baseUrl: "", keyUrl: "", note: "不需要网络与 Key，用脚本演示预演、确认与停止流程。", needsKey: false, color: "#34A853", models: [{ id: "demo:scripted", label: "离线脚本演示", vision: false }] },
];

function defaultConfig(): AppConfig {
  return {
    theme: "system", seed: "blue", autostart: false, shortcut: "Alt+Space", talkStyle: "hold", mode: "background",
    confirmations: true, confirmTimeoutS: 30, driveAllowed: false, pointerTolerance: "normal", privacyMode: "whole",
    privateApp: null, showCompanion: true, drawVisible: true,
    planner: { provider: "bailian", baseUrl: "https://dashscope.aliyuncs.com/compatible-mode/v1", model: "qwen3-vl-plus", keyAccount: "", extraHeaders: {}, visionOverride: null, protocol: "auto" },
    decider: { mode: "local", provider: { provider: "", baseUrl: "", model: "", keyAccount: "", extraHeaders: {}, visionOverride: null, protocol: "auto" } },
    stt: { engine: "apple", provider: "siliconflow", baseUrl: "https://api.siliconflow.cn/v1", model: "FunAudioLLM/SenseVoiceSmall", keyAccount: "", language: "zh", hotwords: ["微信", "钉钉", "飞书", "WPS", "B站", "小红书", "支付宝", "轻落", "小落"] },
    tts: { engine: "edge", enabled: true, provider: "siliconflow", baseUrl: "https://api.siliconflow.cn/v1", model: "FunAudioLLM/CosyVoice2-0.5B", keyAccount: "", voice: "FunAudioLLM/CosyVoice2-0.5B:alex", edgeVoice: "zh-CN-XiaoxiaoNeural", macVoice: "", speed: 1.0 },
    live: { silenceMs: 1400 },
    grounder: null, appNotesEnabled: true, memoryEnabled: true, updateUrl: "", onboardingDone: true, disclosureAcceptedAt: now - 86400000,
    maxTurns: 12, maxSeconds: 240, captureMaxEdge: 1280, heartbeatS: 2.0, firstRun: false,
  };
}

function step(taskId: string, idx: number, kind: StepRecord["kind"], text: string, status: StepRecord["status"], detail?: string | null, ms?: number): StepRecord {
  return { id: idx + Math.floor(Math.random() * 100000), taskId, idx, kind, text, status, detail: detail ?? null, durationMs: ms ?? null };
}

function sampleTasks(): Task[] {
  const t1: Task = {
    id: "t-8f3a91c2d0", title: "给微信文件传输助手发消息：会议改到下午三点", prompt: "给微信文件传输助手发消息：会议改到下午三点", mode: "background", source: "text", targetApp: "微信", status: "done",
    summary: "消息已发送到文件传输助手。", createdAt: now - 2 * 60000, finishedAt: now - 2 * 60000 + 6400, durationMs: 6400, routineSaved: false,
    steps: [
      step("t-8f3a91c2d0", 1, "plan", "正在查看屏幕", "done", "微信 · 文件传输助手", 420),
      step("t-8f3a91c2d0", 2, "command", "在元素 #0「输入框」输入「会议改到下午三点」", "done", "后台模式 · 未移动鼠标", 310),
      step("t-8f3a91c2d0", 3, "confirm", "发送消息到「文件传输助手」", "done", "你点击了「立即执行」", 2380),
      step("t-8f3a91c2d0", 4, "command", "点击「发送(S)」", "done", null, 180),
      step("t-8f3a91c2d0", 5, "answer", "消息已发送到文件传输助手。", "done", null, 90),
    ],
  };
  const t2: Task = {
    id: "t-2b71c0e4a9", title: "在 B 站搜索 猫", prompt: "在 B 站搜索 猫", mode: "background", source: "instant", status: "done",
    summary: "已在 B 站搜索「猫」。", createdAt: now - 3600000, finishedAt: now - 3600000 + 2100, durationMs: 2100, routineSaved: true,
    steps: [
      step("t-2b71c0e4a9", 1, "command", "打开 B 站搜索「猫」", "done", null, 900),
      step("t-2b71c0e4a9", 2, "answer", "已在 B 站搜索「猫」。", "done", null, 40),
    ],
  };
  const t3: Task = {
    id: "t-5c9e21ab77", title: "打开 WPS 并新建一个空白文档", prompt: "打开 WPS 并新建一个空白文档", mode: "drive", source: "voice", status: "failed",
    summary: "没有找到「新建文档」按钮，已停止。", createdAt: now - 86400000 - 5400000, finishedAt: now - 86400000 - 5400000 + 18200, durationMs: 18200, routineSaved: false,
    steps: [
      step("t-5c9e21ab77", 1, "plan", "正在查看屏幕", "done", "WPS Office", 510),
      step("t-5c9e21ab77", 2, "command", "点击「新建」", "done", null, 260),
      step("t-5c9e21ab77", 3, "command", "点击「新建文档」", "failed", "屏幕上没有找到该控件", 12100),
      step("t-5c9e21ab77", 4, "answer", "没有找到「新建文档」按钮，已停止。", "done", null, 60),
    ],
  };
  const t4: Task = {
    id: "t-91d0ff32b4", title: "往下滚一屏", prompt: "往下滚一屏", mode: "dry-run", source: "voice", status: "stopped", summary: "你停止了任务。",
    createdAt: now - 86400000 - 3600000, finishedAt: now - 86400000 - 3600000 + 800, durationMs: 800, routineSaved: false,
    steps: [step("t-91d0ff32b4", 1, "command", "预览：向下滚动一屏", "cancelled", "预演模式", 12)],
  };
  return [t1, t2, t3, t4];
}

const routines: Routine[] = [
  { id: "r-1a2b3c4d", name: "每日钉钉签到", prompt: "帮我在钉钉里完成每日签到", targetApp: "钉钉", enabled: true, createdAt: now - 5 * 86400000, updatedAt: now - 86400000, steps: [{ type: "click_label", label: "工作台" }, { type: "click_label", label: "考勤打卡" }, { type: "plan", hint: "按原请求继续完成签到" }] },
  { id: "r-5e6f7a8b", name: "周五发周报", prompt: "把本周周报发给组长", targetApp: "飞书", enabled: true, createdAt: now - 3 * 86400000, updatedAt: now - 2 * 86400000, steps: [{ type: "open", target: "飞书" }, { type: "plan", hint: "按原请求重新完成" }] },
  { id: "r-9c0d1e2f", name: "打开常用文档", prompt: "打开 WPS 里最近编辑的文档", targetApp: "WPS Office", enabled: false, createdAt: now - 8 * 86400000, updatedAt: now - 4 * 86400000, steps: [{ type: "click_label", label: "最近" }] },
];

interface MockState {
  config: AppConfig;
  tasks: Task[];
  routines: Routine[];
  notes: AppNote[];
  memories: MemoryItem[];
  hasKeys: Record<string, boolean>;
  speechModels: SpeechModelStatus[];
  active: Task | null;
  confirm: ConfirmRequest | null;
  talking: boolean;
  live: boolean;
}

function initialState(): MockState {
  const cfg = defaultConfig();
  const params = new URLSearchParams(window.location.search);
  if (params.get("onboarding") === "1") { cfg.onboardingDone = false; cfg.firstRun = true; cfg.disclosureAcceptedAt = null; }
  if (params.get("theme") === "dark") cfg.theme = "dark";
  if (params.get("theme") === "light") cfg.theme = "light";
  const seed = params.get("seed");
  if (seed === "green" || seed === "purple" || seed === "orange" || seed === "blue") cfg.seed = seed;
  if (params.get("empty") === "1") {
    return { config: cfg, tasks: [], routines: [], notes: [], memories: [], hasKeys: {}, speechModels: [], active: null, confirm: null, talking: false, live: false };
  }
  // Preview states for visual checks of the transparent overlay / confirm pill windows.
  const preview = params.get("preview");
  if (preview === "overlay") {
    const st = { config: cfg, tasks: [], routines: [], notes: [], memories: [], hasKeys: {}, speechModels: [], active: null, confirm: null, talking: true, live: false } as MockState;
    return st;
  }
  if (preview === "thinking") {
    const t: Task = { id: "t-preview", title: "给微信文件传输助手发消息：会议改到下午三点", prompt: "给微信文件传输助手发消息：会议改到下午三点", mode: "background", source: "voice", targetApp: "微信", status: "running", createdAt: Date.now() - 3200, steps: [step("t-preview", 1, "plan", "正在查看屏幕", "done", "微信 · 文件传输助手", 420)], routineSaved: false };
    return { config: cfg, tasks: [t], routines: [], notes: [], memories: [], hasKeys: {}, speechModels: [], active: t, confirm: null, talking: false, live: false };
  }
  if (preview === "confirm" || preview === "pay") {
    const pay = preview === "pay";
    const c: ConfirmRequest = { id: "c-preview", taskId: "t-preview", title: pay ? "支付订单「瑞幸咖啡 ¥19.9」" : "发送消息到「文件传输助手」", detail: pay ? "即将点击「立即支付」，会从你的账户扣款。" : "即将点击「发送(S)」，消息内容会真正发给对方。", category: pay ? "payment" : "send", expiresAtMs: Date.now() + (pay ? 12000 : 26000), anchor: null };
    return { config: cfg, tasks: [], routines: [], notes: [], memories: [], hasKeys: {}, speechModels: [], active: null, confirm: c, talking: false, live: false };
  }
  return {
    config: cfg,
    tasks: sampleTasks(),
    routines: [...routines],
    notes: [
      { appKey: "wechat", appName: "微信", content: "发消息前先确认收件人是文件传输助手", position: 0 },
      { appKey: "dingtalk", appName: "钉钉", content: "打卡入口在「工作台 → 考勤打卡」", position: 0 },
    ],
    memories: [
      { id: 1, content: "用户习惯用微信文件传输助手临时记笔记", createdAt: now - 3 * 86400000 },
      { id: 2, content: "周报每周五下午发给组长，使用飞书", createdAt: now - 86400000 },
    ],
    hasKeys: { bailian: true, siliconflow: false },
    speechModels: [
      { id: "whisper:base", label: "Whisper Base（轻量）", filename: "ggml-base-q5_1.bin", url: "https://hf-mirror.com/gerganov/whisper.cpp/resolve/main/ggml-base-q5_1.bin", sizeMb: 60, note: "约 60 MB，速度最快，适合日常短指令。", installed: false },
      { id: "whisper:small", label: "Whisper Small（更准）", filename: "ggml-small-q5_1.bin", url: "https://hf-mirror.com/gerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin", sizeMb: 190, note: "约 190 MB，中文识别更准确，占用更多内存。", installed: false },
    ],
    active: null, confirm: null, talking: false, live: false,
  };
}

let state: MockState = initialState();

function bootstrap(): Bootstrap {
  const cfg = state.config;
  const preset = PRESETS.find((p) => p.id === cfg.planner.provider);
  const hasKey = !!state.hasKeys[cfg.planner.provider];
  const isDemo = cfg.planner.provider === "demo" || !hasKey;
  const perms: Permissions = { screen: true, accessibility: true, inputMonitoring: true, microphone: true, notes: [] };
  const targets: AppTarget[] = [{ appName: "微信", app_name: "微信", pid: 4321, title: "微信" }];
  return {
    version: "1.0.0", os: navigator.platform.toLowerCase().includes("win") ? "windows" : "macos", arch: "arm64", dataDir: "~/Library/Application Support/com.qingluo.desktop",
    config: cfg, mode: cfg.mode, companion: state.talking ? "listening" : state.active ? "working" : "idle", activeTask: state.active,
    tasks: [...state.tasks].sort((a, b) => b.createdAt - a.createdAt), routines: state.routines, notes: state.notes, memories: state.memories,
    presets: PRESETS, permissions: perms, targets, control: { port: 8765, token: "mock-token-not-real", pid: 12345 },
    liveActive: state.live, talking: state.talking, partial: state.talking ? "小落，给文件传输助手发消息说会议改到下午三点" : "", speechModels: state.speechModels, hasKeys: state.hasKeys,
    planner: { provider: cfg.planner.provider, model: cfg.planner.model, modelLabel: isDemo ? "演示模型（离线）" : `${cfg.planner.model}`, providerName: isDemo ? "演示模型" : (preset?.name || "自定义服务"), isDemo, vision: !isDemo && cfg.planner.visionOverride !== false },
    pendingConfirm: state.confirm, shortcutError: null,
  };
}

function sleep(ms: number) { return new Promise((r) => setTimeout(r, ms)); }

function updateTask(t: Task) {
  t.steps = [...t.steps];
  const i = state.tasks.findIndex((x) => x.id === t.id);
  if (i >= 0) state.tasks[i] = t; else state.tasks.unshift(t);
  if (state.active?.id === t.id) state.active = t;
}

function pushStep(task: Task, kind: StepRecord["kind"], text: string, status: StepRecord["status"], detail?: string | null, ms?: number): StepRecord {
  const s = step(task.id, task.steps.length + 1, kind, text, status, detail, ms);
  task.steps = [...task.steps, s];
  updateTask(task);
  emit({ kind: "step_added", task_id: task.id, step: s });
  return s;
}

function finish(s: StepRecord) {
  s.status = "done";
  emit({ kind: "step_updated", task_id: s.taskId, step: { ...s } });
}

async function simulateTask(task: Task) {
  const t = { ...task };
  state.active = t;
  updateTask(t);
  emit({ kind: "state", state: "thinking" });
  emit({ kind: "task_updated", task: t });
  await sleep(380);
  const plan = pushStep(t, "plan", "正在查看屏幕", "running", t.targetApp || "微信");
  await sleep(520);
  finish(plan);
  const wantsSend = /发消息|发送|给.*发/.test(t.prompt);
  if (wantsSend) {
    const s1 = pushStep(t, "command", "在元素 #0「输入框」输入文本", "done", "后台模式 · 未移动鼠标", 280);
    await sleep(260);
    const confirm: ConfirmRequest = {
      id: "c-" + Math.random().toString(36).slice(2, 10), taskId: t.id, title: "发送消息到「文件传输助手」", detail: "即将点击「发送(S)」，消息内容会真正发给对方。", category: "send",
      expiresAtMs: Date.now() + state.config.confirmTimeoutS * 1000, anchor: [960, 830],
    };
    state.confirm = confirm;
    emit({ kind: "state", state: "paused" });
    emit({ kind: "confirm_request", request: confirm });
    const approved = await waitConfirm(confirm);
    state.confirm = null;
    emit({ kind: "confirm_resolved", id: confirm.id, approved, reason: approved ? "你点击了「立即执行」" : "确认超时，未执行" });
    if (!approved) {
      pushStep(t, "confirm", "发送消息到「文件传输助手」", "cancelled", "确认超时或已取消");
      t.status = "stopped"; t.summary = "确认超时或已取消，没有发送。"; t.finishedAt = Date.now(); t.durationMs = t.finishedAt - t.createdAt;
      updateTask(t); state.active = null;
      emit({ kind: "state", state: "idle" });
      emit({ kind: "task_finished", task_id: t.id, status: "stopped", summary: t.summary });
      return;
    }
    closeConfirmWait(confirm.id, true);
    pushStep(t, "confirm", "发送消息到「文件传输助手」", "done", "你点击了「立即执行」", 2380);
    await sleep(200);
    pushStep(t, "command", "点击「发送(S)」", "done", null, 180);
    await sleep(160);
    const ans = "消息已发送到文件传输助手。";
    pushStep(t, "answer", ans, "done");
    emit({ kind: "answer", task_id: t.id, text: ans });
    t.status = "done"; t.summary = ans; t.finishedAt = Date.now(); t.durationMs = t.finishedAt - t.createdAt;
    updateTask(t); state.active = null;
    emit({ kind: "state", state: "done" });
    emit({ kind: "task_finished", task_id: t.id, status: "done", summary: ans });
    setTimeout(() => emit({ kind: "state", state: "idle" }), 1800);
    void s1;
    return;
  }
  await sleep(240);
  const cmdText = t.prompt.includes("滚") ? "向下滚动一屏" : t.prompt.includes("打开") ? `打开「${t.prompt.replace(/^.*打开/, "").trim() || "应用"}」` : `执行：${t.prompt}`;
  pushStep(t, "command", cmdText, "done", t.mode === "dry-run" ? "预演模式 · 只标记不操作" : null, 140 + Math.floor(Math.random() * 200));
  await sleep(280);
  const ans = t.prompt.includes("滚") ? "已向下滚动一屏。" : t.prompt.includes("总结") ? "当前屏幕是一个聊天窗口，最近一条消息来自文件传输助手。" : "已经完成了。";
  pushStep(t, "answer", ans, "done");
  emit({ kind: "answer", task_id: t.id, text: ans });
  t.status = "done"; t.summary = ans; t.finishedAt = Date.now(); t.durationMs = t.finishedAt - t.createdAt;
  updateTask(t); state.active = null;
  emit({ kind: "state", state: "done" });
  emit({ kind: "task_finished", task_id: t.id, status: "done", summary: ans });
  setTimeout(() => emit({ kind: "state", state: "idle" }), 1800);
}

const confirmWaiters = new Map<string, (approved: boolean) => void>();
function waitConfirm(c: ConfirmRequest): Promise<boolean> {
  return new Promise((resolve) => {
    const ms = Math.max(1000, c.expiresAtMs - Date.now());
    const timer = setTimeout(() => { confirmWaiters.delete(c.id); resolve(false); }, ms);
    confirmWaiters.set(c.id, (ok) => { clearTimeout(timer); resolve(ok); });
  });
}
function closeConfirmWait(id: string, ok: boolean) { const w = confirmWaiters.get(id); if (w) { confirmWaiters.delete(id); w(ok); } }

export async function mockInvoke<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  const a = args || {};
  switch (cmd) {
    case "bootstrap": case "state_dump": return bootstrap() as T;
    case "set_config": {
      state.config = { ...state.config, ...(a.config as AppConfig) };
      emit({ kind: "config_changed" });
      emit({ kind: "mode_changed", mode: state.config.mode });
      return state.config as T;
    }
    case "set_mode": {
      const mode = a.mode as AppConfig["mode"];
      state.config.mode = mode;
      emit({ kind: "mode_changed", mode });
      emit({ kind: "config_changed" });
      return undefined as T;
    }
    case "save_api_key": state.hasKeys[a.account as string] = true; emit({ kind: "config_changed" }); return undefined as T;
    case "delete_api_key": state.hasKeys[a.account as string] = false; emit({ kind: "config_changed" }); return undefined as T;
    case "test_provider": await sleep(650); return `连接成功，模型回复：可用` as T;
    case "list_models": {
      const p = PRESETS.find((x) => x.id === a.provider);
      return [p?.models || [], null] as T;
    }
    case "submit_task": {
      await sleep(120);
      const text = String(a.text || "");
      const task: Task = { id: "t-" + Math.random().toString(36).slice(2, 12), title: text.length > 28 ? text.slice(0, 28) + "…" : text, prompt: text, mode: state.config.mode === "drive" ? "drive" : state.config.mode, source: String(a.source || "text"), targetApp: "微信", status: "running", createdAt: Date.now(), steps: [], routineSaved: false };
      state.tasks.unshift(task);
      void simulateTask(task);
      return task as T;
    }
    case "stop_task": {
      if (state.active) {
        const t = state.active;
        t.status = "stopped"; t.summary = "你停止了任务。"; t.finishedAt = Date.now(); t.durationMs = t.finishedAt - t.createdAt;
        updateTask(t); state.active = null;
        if (state.confirm) { closeConfirmWait(state.confirm.id, false); }
        emit({ kind: "confirm_resolved", id: state.confirm?.id || "", approved: false, reason: "你停止了任务" });
        emit({ kind: "task_finished", task_id: t.id, status: "stopped", summary: t.summary });
      }
      emit({ kind: "state", state: "idle" });
      return undefined as T;
    }
    case "confirm_reply": {
      closeConfirmWait(String(a.id), !!a.approved);
      return true as T;
    }
    case "pending_confirm": return state.confirm as T;
    case "start_talk": {
      state.talking = true;
      emit({ kind: "state", state: "listening" });
      emit({ kind: "talk_state", listening: true, partial: "" });
      setTimeout(() => { if (state.talking) emit({ kind: "talk_state", listening: true, partial: "小落，往下滚一屏" }); }, 600);
      return undefined as T;
    }
    case "stop_speaking": return undefined as T;
    case "stop_talk": {
      if (!state.talking) return undefined as T;
      state.talking = false;
      emit({ kind: "talk_state", listening: false, partial: "小落，往下滚一屏" });
      emit({ kind: "transcript", task_id: null, text: "小落，往下滚一屏", partial: false, source: "voice" });
      setTimeout(() => { void mockInvoke("submit_task", { text: "往下滚一屏", source: "voice" }); }, 150);
      return undefined as T;
    }
    case "tts_preview": await sleep(200); return undefined as T;
    case "start_live": {
      state.live = true;
      emit({ kind: "live_state", state: "connecting", detail: null });
      setTimeout(() => { if (state.live) emit({ kind: "live_state", state: "listening", detail: null }); }, 400);
      setTimeout(() => { if (state.live) emit({ kind: "live_state", state: "transcript", detail: "帮我看看现在屏幕上是哪个窗口" }); }, 1000);
      setTimeout(() => { if (state.live) emit({ kind: "live_state", state: "thinking", detail: null }); }, 1600);
      setTimeout(() => { if (state.live) emit({ kind: "live_state", state: "speaking", detail: null }); }, 2400);
      setTimeout(() => { if (state.live) emit({ kind: "live_state", state: "listening", detail: null }); }, 3400);
      return undefined as T;
    }
    case "stop_live": state.live = false; emit({ kind: "live_state", state: "idle", detail: null }); return undefined as T;
    case "voice_catalog": return {
      edge: [
        { id: "zh-CN-XiaoxiaoNeural", label: "晓晓", note: "温暖自然女声（默认）" },
        { id: "zh-CN-XiaoyiNeural", label: "晓伊", note: "活泼女声" },
        { id: "zh-CN-YunxiNeural", label: "云希", note: "阳光男声" },
        { id: "zh-CN-YunyangNeural", label: "云扬", note: "专业播报男声" },
      ],
      system: [
        { id: "Tingting", name: "婷婷", lang: "zh_CN" },
        { id: "Sinji", name: "善怡", lang: "zh_HK" },
      ],
    } as T;
    case "list_tasks": {
      const q = String(a.query || "").trim().toLowerCase();
      return [...state.tasks].sort((x, y) => y.createdAt - x.createdAt).filter((t) => !q || t.title.toLowerCase().includes(q) || t.prompt.toLowerCase().includes(q)) as T;
    }
    case "get_task": return (state.tasks.find((t) => t.id === a.id) || null) as T;
    case "delete_task": state.tasks = state.tasks.filter((t) => t.id !== a.id); return undefined as T;
    case "save_routine_from_task": {
      const t = state.tasks.find((x) => x.id === a.taskId);
      if (!t) throw new Error("找不到这个任务。");
      if (t.status !== "done") throw new Error("只有成功完成的任务才能存为例程。");
      const name = String(a.name || "").trim();
      if (!name) throw new Error("请为例程起一个名字。");
      if (state.routines.some((r) => r.name === name)) throw new Error("已经有同名的例程了，请换一个名字。");
      const r: Routine = { id: "r-" + Math.random().toString(36).slice(2, 10), name, prompt: t.prompt, targetApp: t.targetApp || null, enabled: true, createdAt: Date.now(), updatedAt: Date.now(), steps: [{ type: "click_label", label: "文件传输助手" }, { type: "plan", hint: "按原请求重新完成" }] };
      state.routines = [r, ...state.routines]; t.routineSaved = true; updateTask(t);
      return r as T;
    }
    case "list_routines": return [...state.routines] as T;
    case "update_routine": {
      const r = { ...(a.routine as Routine), updatedAt: Date.now() };
      state.routines = state.routines.map((x) => (x.id === r.id ? r : x));
      return r as T;
    }
    case "delete_routine": state.routines = state.routines.filter((r) => r.id !== a.id); return undefined as T;
    case "run_routine": {
      const r = state.routines.find((x) => x.id === a.id);
      if (!r) throw new Error("找不到这个例程。");
      if (!r.enabled) throw new Error("这个例程已停用，请先启用。");
      return mockInvoke<T>("submit_task", { text: `运行例程 ${r.name}`, source: "routine" });
    }
    case "list_app_notes": return [...state.notes] as T;
    case "add_app_note": {
      const appKey = String(a.appKey || "").trim().toLowerCase();
      const content = String(a.content || "").trim();
      const appName = String(a.appName || appKey);
      if (!appKey) throw new Error("需要指定应用。");
      if (!content) throw new Error("笔记内容不能为空。");
      const mine = state.notes.filter((n) => n.appKey === appKey);
      if (mine.length >= 5) throw new Error(`「${appName}」已经有 5 条笔记，达到上限。`);
      if (mine.length === 0 && new Set(state.notes.map((n) => n.appKey)).size >= 10) throw new Error("最多为 10 个应用保存专属笔记。");
      if (mine.some((n) => n.content === content)) throw new Error("这条笔记已经存在。");
      const n: AppNote = { appKey, appName, content, position: mine.length };
      state.notes = [...state.notes, n];
      return n as T;
    }
    case "delete_app_note": state.notes = state.notes.filter((n) => !(n.appKey === a.appKey && n.content === a.content)); return undefined as T;
    case "list_memories": return [...state.memories] as T;
    case "add_memory": {
      const content = String(a.content || "").trim();
      if (!content) throw new Error("记忆内容不能为空。");
      const m: MemoryItem = { id: Date.now(), content, createdAt: Date.now() };
      state.memories = [m, ...state.memories];
      return m as T;
    }
    case "delete_memory": state.memories = state.memories.filter((m) => m.id !== a.id); return undefined as T;
    case "list_targets": return [{ appName: "微信", app_name: "微信", pid: 4321, title: "微信" }, { appName: "钉钉", app_name: "钉钉", pid: 5210, title: "钉钉" }, { appName: "飞书", app_name: "飞书", pid: 6132, title: "飞书" }] as T;
    case "set_overlay_hit_rects": return undefined as T;
    case "permissions": return { screen: true, accessibility: true, inputMonitoring: true, microphone: true, notes: [] } as T;
    case "open_permission": return { screen: true, accessibility: true, inputMonitoring: true, microphone: true, notes: [] } as T;
    case "accept_disclosure": state.config = { ...state.config, disclosureAcceptedAt: Date.now() }; emit({ kind: "config_changed" }); return state.config as T;
    case "complete_onboarding": state.config = { ...state.config, onboardingDone: true, firstRun: false }; emit({ kind: "config_changed" }); return state.config as T;
    case "export_data": {
      const s: ExportSummary = { path: String(a.path || "~/Library/Application Support/com.qingluo.desktop/exports/qingluo-export-20261217-103000.zip"), files: ["config.json", "qingluo.db", "logs/runs/t-8f3a91c2d0.jsonl", "manifest.json"], bytes: 48213, exportedAt: Date.now() };
      return s as T;
    }
    case "delete_all_data": state.tasks = []; state.routines = []; state.notes = []; state.memories = []; state.hasKeys = {}; state.config = defaultConfig(); emit({ kind: "config_changed" }); return undefined as T;
    case "check_update": { const u: UpdateCheck = { available: false, current: "1.0.0", latest: "1.0.0", notes: "当前已是最新开发版（尚未配置更新地址）。" }; return u as T; }
    case "control_info": return { port: 8765, token: "mock-token-not-real", pid: 12345 } as T;
    case "speech_models": return [...state.speechModels] as T;
    case "install_speech_model": {
      const id = String(a.id);
      const m = state.speechModels.find((x) => x.id === id);
      if (!m) throw new Error("未知的语音模型");
      const total = m.sizeMb * 1024 * 1024;
      for (let i = 1; i <= 5; i++) { await sleep(220); emitNamed("speech-model-progress", { id, downloaded: Math.floor((total * i) / 5), total }); }
      m.installed = true; m.installedBytes = total; m.path = `models/${m.filename}`;
      return { ...m } as T;
    }
    case "remove_speech_model": { const m = state.speechModels.find((x) => x.id === a.id); if (m) { m.installed = false; m.installedBytes = null; m.path = null; } return undefined as T; }
    case "curated": return (PRESETS.find((p) => p.id === a.provider)?.models || []) as T;
    case "presets": return PRESETS as T;
    case "preset_detail": return (PRESETS.find((p) => p.id === a.provider) || null) as T;
    default:
      console.warn("[mock] unhandled command", cmd, a);
      return undefined as T;
  }
}

/** Lets the browser test harness drive events (e.g. overlay confirm) when no task is running. */
export function mockEmitForTest(ev: CoreEvent) { emit(ev); }
export function mockReset() { state = initialState(); }
export function mockSetConfig(patch: Partial<AppConfig>) { state.config = { ...state.config, ...patch }; }
export type { ModelInfo };
