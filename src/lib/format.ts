import type { Mode, StepKind, TaskStatus } from "../types";

export function timeAgo(ms: number, now = Date.now()): string {
  const diff = Math.max(0, now - ms);
  const min = Math.floor(diff / 60000);
  if (min < 1) return "刚刚";
  if (min < 60) return `${min} 分钟前`;
  const h = Math.floor(min / 60);
  if (h < 24) return `${h} 小时前`;
  const d = Math.floor(h / 24);
  if (d === 1) return "昨天";
  if (d < 7) return `${d} 天前`;
  return dayLabel(ms);
}

export function dayLabel(ms: number): string {
  const d = new Date(ms);
  const now = new Date();
  const sameDay = (a: Date, b: Date) => a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
  const yesterday = new Date(now); yesterday.setDate(now.getDate() - 1);
  if (sameDay(d, now)) return "今天";
  if (sameDay(d, yesterday)) return "昨天";
  return `${d.getMonth() + 1} 月 ${d.getDate()} 日`;
}

export function clock(ms: number): string {
  const d = new Date(ms);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

export function fmtDuration(ms?: number | null): string {
  if (ms == null) return "—";
  if (ms < 1000) return `${ms} 毫秒`;
  const s = ms / 1000;
  if (s < 60) return `${s.toFixed(1)} 秒`;
  return `${Math.floor(s / 60)} 分 ${Math.round(s % 60)} 秒`;
}

export function fmtBytes(n?: number | null): string {
  if (n == null) return "—";
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  if (n < 1024 * 1024 * 1024) return `${(n / 1048576).toFixed(1)} MB`;
  return `${(n / 1073741824).toFixed(2)} GB`;
}

export function stepLabel(kind: StepKind): string {
  switch (kind) {
    case "info": return "信息";
    case "plan": return "规划";
    case "command": return "命令";
    case "confirm": return "确认";
    case "say": return "播报";
    case "answer": return "回答";
    case "transcript": return "转写";
  }
}

export const MODE_ICON_KEY: Record<Mode, string> = { "dry-run": "👁", background: "🪟", drive: "🖱", guide: "🎓" };
export const STATUS_TONE: Record<TaskStatus, "default" | "primary" | "success" | "error" | "warning"> = {
  pending: "default", running: "primary", "waiting-confirm": "warning", done: "success", stopped: "default", failed: "error",
};

/** Short badge text for a provider card, e.g. "百炼" → "百". */
export function initialOf(name: string): string {
  return name.trim().charAt(0) || "轻";
}

export function providerColor(id: string, fallback = "#0052D9"): string {
  const map: Record<string, string> = {
    volcengine: "#1664FF", bailian: "#615CED", tencent: "#0052D9", deepseek: "#4D6BFE", zhipu: "#3859FF",
    minimax: "#E2166B", kimi: "#111827", siliconflow: "#7C3AED", qianfan: "#2932E1", custom: "#5F6368",
    ollama: "#111827", lmstudio: "#0EA5E9", openai: "#10A37F", anthropic: "#D97757", gemini: "#4285F4", openrouter: "#6366F1", demo: "#0052D9",
  };
  return map[id] || fallback;
}

export function categoryTone(category: string): "error" | "warning" | "primary" {
  if (category === "payment") return "error";
  if (category === "send" || category === "delete") return "warning";
  return "primary";
}

export function categoryLabel(category: string): string {
  switch (category) {
    case "send": return "发送内容";
    case "delete": return "删除操作";
    case "payment": return "支付 / 下单";
    case "credentials": return "凭据 / 验证码";
    case "system": return "系统设置";
    case "other": return "需要确认";
    default: return "需要确认";
  }
}
