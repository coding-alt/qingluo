import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Box, Typography } from "@mui/material";
import { useTheme } from "@mui/material/styles";
import { hideWindow, setOverlayHitRects, showWindow } from "../api";
import { useApp } from "../store";
import type { CompanionState, DrawOp } from "../types";

const STATE_COLOR: Record<CompanionState, (t: { primary: string; tertiary: string; error: string; success: string; outline: string }) => string> = {
  idle: (t) => t.outline,
  listening: (t) => t.primary,
  thinking: (t) => t.tertiary,
  working: (t) => t.primary,
  paused: () => "#E37318",
  error: (t) => t.error,
  done: (t) => t.success,
};

/** Maps capture-frame pixels (max edge = captureMaxEdge) to overlay logical pixels. */
function useFrameMapper() {
  const maxEdge = useApp((s) => s.config?.captureMaxEdge ?? 1280);
  const [vp, setVp] = useState({ w: window.innerWidth || 1440, h: window.innerHeight || 900, dpr: window.devicePixelRatio || 1 });
  useEffect(() => {
    const on = () => setVp({ w: window.innerWidth || 1440, h: window.innerHeight || 900, dpr: window.devicePixelRatio || 1 });
    window.addEventListener("resize", on);
    return () => window.removeEventListener("resize", on);
  }, []);
  const physW = vp.w * vp.dpr;
  const physH = vp.h * vp.dpr;
  const scale = Math.min(1, maxEdge / Math.max(physW, physH, 1));
  const f = 1 / (scale * vp.dpr);
  return (x: number, y: number): [number, number] => [x * f, y * f];
}

function DrawLayer({ ops, map, onDismissCard }: { ops: DrawOp[]; map: (x: number, y: number) => [number, number]; onDismissCard: (index: number) => void }) {
  const theme = useTheme();
  const t = theme.tokens;
  const stroke = t.primary;
  const fill = `${t.primary}1f`;
  const labelBg = t.primary;
  const cards: React.ReactNode[] = [];
  const shapes: React.ReactNode[] = [];
  ops.forEach((op, i) => {
    const key = `op-${i}`;
    switch (op.kind) {
      case "box": {
        const [x, y] = map(op.x || 0, op.y || 0);
        const [x2, y2] = map((op.x || 0) + (op.w || 0), (op.y || 0) + (op.h || 0));
        shapes.push(
          <g key={key} className="ql-pop">
            <rect x={x} y={y} width={Math.max(4, x2 - x)} height={Math.max(4, y2 - y)} rx={10} fill={fill} stroke={stroke} strokeWidth={3} />
            {op.label && <LabelTag x={x} y={y - 12} text={op.label} bg={labelBg} />}
          </g>,
        );
        break;
      }
      case "circle": {
        const [cx, cy] = map(op.x || 0, op.y || 0);
        const [cx2] = map((op.x || 0) + (op.r || 0), op.y || 0);
        const r = Math.max(10, Math.abs(cx2 - cx));
        shapes.push(
          <g key={key} className="ql-pop">
            <circle cx={cx} cy={cy} r={r} fill={fill} stroke={stroke} strokeWidth={3} />
            {op.label && <LabelTag x={cx} y={cy - r - 12} text={op.label} bg={labelBg} />}
          </g>,
        );
        break;
      }
      case "ellipse": {
        const [x, y] = map(op.x || 0, op.y || 0);
        const [x2, y2] = map((op.x || 0) + (op.w || 0), (op.y || 0) + (op.h || 0));
        shapes.push(
          <g key={key} className="ql-pop">
            <ellipse cx={(x + x2) / 2} cy={(y + y2) / 2} rx={Math.max(4, (x2 - x) / 2)} ry={Math.max(4, (y2 - y) / 2)} fill={fill} stroke={stroke} strokeWidth={3} />
            {op.label && <LabelTag x={x} y={y - 12} text={op.label} bg={labelBg} />}
          </g>,
        );
        break;
      }
      case "line": {
        const [x1, y1] = map(op.x1 || 0, op.y1 || 0);
        const [x2, y2] = map(op.x2 || 0, op.y2 || 0);
        shapes.push(<line key={key} x1={x1} y1={y1} x2={x2} y2={y2} stroke={stroke} strokeWidth={4} strokeLinecap="round" />);
        break;
      }
      case "arrow": {
        const [x1, y1] = map(op.x1 || 0, op.y1 || 0);
        const [x2, y2] = map(op.x2 || 0, op.y2 || 0);
        shapes.push(<line key={key} x1={x1} y1={y1} x2={x2} y2={y2} stroke={stroke} strokeWidth={4} strokeLinecap="round" markerEnd="url(#ql-arrow)" />);
        if (op.label) shapes.push(<LabelTag key={`${key}-l`} x={(x1 + x2) / 2} y={Math.min(y1, y2) - 14} text={op.label} bg={labelBg} />);
        break;
      }
      case "stroke": {
        const pts = (op.points || []).map(([px, py]) => map(px, py).join(",")).join(" ");
        shapes.push(<polyline key={key} points={pts} fill="none" stroke={stroke} strokeWidth={4} strokeLinecap="round" strokeLinejoin="round" />);
        break;
      }
      case "step": {
        const [x, y] = map(op.x || 0, op.y || 0);
        shapes.push(
          <g key={key} className="ql-pop">
            <circle cx={x} cy={y} r={18} fill={labelBg} stroke="#fff" strokeWidth={3} />
            <text x={x} y={y + 6} textAnchor="middle" fontSize={17} fontWeight={800} fill="#fff">{op.k ?? i + 1}</text>
            {op.label && <LabelTag x={x + 24} y={y - 12} text={op.label} bg={t.surfaceContainerHighest} fg={t.onSurface} />}
          </g>,
        );
        break;
      }
      case "label": {
        const [x, y] = map(op.x || 0, op.y || 0);
        shapes.push(<LabelTag key={key} x={x} y={y - 14} text={op.text || ""} bg={labelBg} />);
        break;
      }
      case "point": {
        const [x, y] = map(op.x || 0, op.y || 0);
        shapes.push(
          <g key={key} className="ql-pop">
            <circle cx={x} cy={y} r={26} fill="none" stroke={stroke} strokeWidth={3} opacity={0.55} />
            <circle cx={x} cy={y} r={13} fill="none" stroke={stroke} strokeWidth={4} />
            <circle cx={x} cy={y} r={4} fill={stroke} />
            {(op.label || op.describe) && <LabelTag x={x + 22} y={y - 30} text={op.label || op.describe || ""} bg={labelBg} />}
          </g>,
        );
        break;
      }
      case "card": {
        const [x, y] = map(op.x || 0, op.y || 0);
        cards.push(<FloatingCard key={key} x={x} y={y} text={op.text || ""} onDismiss={() => onDismissCard(i)} />);
        break;
      }
      default:
        break;
    }
  });
  return (
    <>
      <svg width="100%" height="100%" style={{ position: "absolute", inset: 0, pointerEvents: "none", overflow: "visible" }}>
        <defs>
          <marker id="ql-arrow" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
            <path d="M 0 0 L 10 5 L 0 10 z" fill={stroke} />
          </marker>
        </defs>
        {shapes}
      </svg>
      {cards}
    </>
  );
}

/** Model-generated answer card. Fixed header keeps the close button reachable while the body
 *  scrolls; the card stays inside the screen and uses a comfortable reading width. */
function FloatingCard({ x, y, text, onDismiss }: { x: number; y: number; text: string; onDismiss: () => void }) {
  const theme = useTheme();
  const t = theme.tokens;
  const dark = theme.palette.mode === "dark";
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState(() => ({
    left: Math.max(12, x),
    top: Math.max(12, y),
    width: Math.min(400, Math.max(240, window.innerWidth - 24)),
    maxHeight: Math.max(120, Math.min(480, window.innerHeight - 24)),
  }));
  useLayoutEffect(() => {
    const update = () => {
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      const width = Math.min(400, Math.max(240, vw - 24));
      const maxHeight = Math.max(120, Math.min(480, vh - 24));
      const el = ref.current;
      const height = el ? Math.min(Math.max(el.offsetHeight, 100), maxHeight) : 140;
      const left = Math.min(Math.max(12, x), Math.max(12, vw - width - 12));
      const top = Math.min(Math.max(12, y), Math.max(12, vh - height - 12));
      setPos((p) => (p.left === left && p.top === top && p.width === width && p.maxHeight === maxHeight ? p : { left, top, width, maxHeight }));
    };
    update();
    const ro = typeof ResizeObserver !== "undefined" && ref.current ? new ResizeObserver(update) : null;
    if (ro && ref.current) ro.observe(ref.current);
    window.addEventListener("resize", update);
    return () => { ro?.disconnect(); window.removeEventListener("resize", update); };
  }, [x, y, text]);
  return (
    <Box ref={ref} className="ql-pop" data-overlay-tip sx={{ pointerEvents: "auto", position: "absolute", left: pos.left, top: pos.top, width: pos.width, maxWidth: "calc(100vw - 24px)", maxHeight: pos.maxHeight, display: "flex", flexDirection: "column", overflow: "hidden", borderRadius: "12px", bgcolor: t.surfaceContainerLow, color: t.onSurface, boxShadow: dark ? "0 8px 28px rgba(0,0,0,0.5)" : "0 8px 24px rgba(0,0,0,0.14)", border: `1px solid ${t.outlineVariant}` }}>
      <Box sx={{ flexShrink: 0, display: "flex", alignItems: "center", gap: 1, pl: 2, pr: 1.25, py: 1.25, borderBottom: `1px solid ${t.outlineVariant}` }}>
        <Box sx={{ width: 20, height: 20, borderRadius: "50%", bgcolor: t.primary, color: t.onPrimary, display: "flex", alignItems: "center", justifyContent: "center", fontSize: 11, fontWeight: 600 }}>落</Box>
        <Typography sx={{ fontSize: 13, fontWeight: 600, color: t.onSurface }}>小落</Typography>
        <Box sx={{ flex: 1 }} />
        <Box component="button" type="button" aria-label="关闭卡片" title="关闭" onClick={onDismiss} sx={{ width: 26, height: 26, borderRadius: "6px", border: "none", background: "transparent", cursor: "pointer", color: t.onSurfaceVariant, fontSize: 18, lineHeight: 1, display: "flex", alignItems: "center", justifyContent: "center", transition: "background-color 160ms, color 160ms", "&:hover": { bgcolor: t.surfaceContainerHigh, color: t.onSurface } }}>×</Box>
      </Box>
      <Box sx={{ flex: 1, minHeight: 0, overflowY: "auto", overscrollBehavior: "contain", px: 2, pt: 1.5, pb: 2.5 }}>
        <Typography sx={{ fontSize: 14, lineHeight: 1.75, whiteSpace: "pre-wrap", wordBreak: "break-word" }}>{text}</Typography>
      </Box>
    </Box>
  );
}

function LabelTag({ x, y, text, bg, fg = "#fff" }: { x: number; y: number; text: string; bg: string; fg?: string }) {
  const w = Math.min(320, Math.max(36, text.length * 15 + 20));
  return (
    <g transform={`translate(${x}, ${y - 26})`}>
      <rect x={0} y={0} width={w} height={28} rx={8} fill={bg} />
      <text x={w / 2} y={19} textAnchor="middle" fontSize={14} fontWeight={700} fill={fg}>{text.length > 18 ? `${text.slice(0, 18)}…` : text}</text>
    </g>
  );
}

function Companion({ state, color }: { state: CompanionState; color: string }) {
  const theme = useTheme();
  const t = theme.tokens;
  const anim = state === "idle" ? "none" : state === "listening" ? "ql-pulse 1.1s ease-in-out infinite" : state === "thinking" ? "ql-bob 1.4s ease-in-out infinite" : state === "working" ? "ql-pulse 0.9s ease-in-out infinite" : state === "paused" ? "ql-bob 1.8s ease-in-out infinite" : state === "error" ? "none" : "ql-pop 400ms both";
  return (
    <Box sx={{ position: "relative", width: 84, height: 84, display: "flex", alignItems: "center", justifyContent: "center" }}>
      {(state === "listening" || state === "working") && (
        <>
          <Box sx={{ position: "absolute", inset: 6, borderRadius: "50%", border: `2px solid ${color}`, animation: "ql-halo 1.6s ease-out infinite" }} />
          <Box sx={{ position: "absolute", inset: 6, borderRadius: "50%", border: `2px solid ${color}`, animation: "ql-halo 1.6s ease-out 0.8s infinite" }} />
        </>
      )}
      {state === "thinking" && (
        <Box sx={{ position: "absolute", inset: 0, borderRadius: "50%", border: "3px dashed transparent", borderTopColor: color, borderRightColor: color, animation: "ql-spin 1.8s linear infinite" }} />
      )}
      <Box sx={{ width: 58, height: 58, borderRadius: "50% 50% 50% 50% / 58% 58% 42% 42%", background: `linear-gradient(145deg, ${color}, ${color}cc)`, boxShadow: `0 6px 20px ${color}55, 0 2px 4px rgba(0,0,0,0.18)`, display: "flex", alignItems: "center", justifyContent: "center", animation: anim, position: "relative", transition: "background 260ms" }}>
        {state === "done" ? (
          <svg width="26" height="26" viewBox="0 0 24 24"><path d="M5 12.5l4.5 4.5L19 7.5" fill="none" stroke="#fff" strokeWidth="3" strokeLinecap="round" strokeLinejoin="round" /></svg>
        ) : state === "error" ? (
          <Typography sx={{ color: "#fff", fontWeight: 900, fontSize: 26, lineHeight: 1 }}>!</Typography>
        ) : state === "paused" ? (
          <Box sx={{ display: "flex", gap: "4px" }}>{[0, 1].map((i) => <Box key={i} sx={{ width: 6, height: 20, borderRadius: "8px", bgcolor: "#fff" }} />)}</Box>
        ) : state === "thinking" ? (
          <Box sx={{ display: "flex", gap: "4px" }}>{[0, 1, 2].map((i) => <Box key={i} sx={{ width: 6, height: 6, borderRadius: "50%", bgcolor: "#fff", animation: `ql-pulse 1s ease-in-out ${i * 0.16}s infinite` }} />)}</Box>
        ) : (
          <Box sx={{ display: "flex", gap: "11px", mt: 0.5 }}>{[0, 1].map((i) => <Box key={i} sx={{ width: 8, height: state === "listening" ? 12 : 8, borderRadius: "50%", bgcolor: "#fff", transition: "height 200ms" }} />)}</Box>
        )}
      </Box>
      {state === "listening" && (
        <Box sx={{ position: "absolute", bottom: -4, display: "flex", gap: "3px", alignItems: "flex-end", height: 16 }}>
          {[0, 1, 2, 3, 4].map((i) => <Box key={i} sx={{ width: 3, height: 14, borderRadius: "8px", bgcolor: color, animation: `ql-wave 0.8s ease-in-out ${i * 0.1}s infinite`, transformOrigin: "bottom" }} />)}
        </Box>
      )}
      {state !== "idle" && <Box sx={{ position: "absolute", top: -4, right: -2, px: 0.75, py: 0.1, borderRadius: "6px", bgcolor: t.surfaceContainerLow, color: t.onSurfaceVariant, fontSize: 10.5, fontWeight: 500, border: `1px solid ${t.outlineVariant}`, whiteSpace: "nowrap" }}>
        {{ idle: "待命", listening: "聆听中", thinking: "思考中", working: "执行中", paused: "等确认", error: "出错了", done: "完成" }[state]}
      </Box>}
    </Box>
  );
}

export function Overlay() {
  const theme = useTheme();
  const t = theme.tokens;
  const init = useApp((s) => s.init);
  const companion = useApp((s) => s.companion);
  const draws = useApp((s) => s.draws);
  const overlayVisible = useApp((s) => s.overlayVisible);
  const talking = useApp((s) => s.talking);
  const partial = useApp((s) => s.partial);
  const liveState = useApp((s) => s.liveState);
  const liveActive = useApp((s) => s.liveActive);
  const lastAnswer = useApp((s) => s.lastAnswer);
  const activeTask = useApp((s) => s.activeTask);
  const config = useApp((s) => s.config);
  const dismissDraw = useApp((s) => s.dismissDraw);
  const dismissAnswer = useApp((s) => s.dismissAnswer);
  const map = useFrameMapper();
  useEffect(() => { void init(); }, [init]);
  useEffect(() => { document.body.dataset.window = "overlay"; }, []);
  useEffect(() => { if (overlayVisible) void showWindow(); else void hideWindow(); }, [overlayVisible]);

  const showCompanion = config?.showCompanion !== false;
  const drawVisible = config?.drawVisible !== false;
  const ops = drawVisible ? draws.filter((d) => d.kind !== "clear") : [];
  const liveCompanion: CompanionState | null = liveActive && liveState.state !== "idle" && liveState.state !== "error"
    ? (liveState.state === "thinking" ? "thinking" : liveState.state === "tool" ? "paused" : liveState.state === "speaking" ? "working" : "listening")
    : null;
  const state: CompanionState = talking ? "listening" : liveCompanion ?? companion;
  const color = STATE_COLOR[state](t);
  const dark = theme.palette.mode === "dark";
  const cardShadow = dark ? "0 8px 28px rgba(0,0,0,0.5)" : "0 8px 24px rgba(0,0,0,0.14)";
  const bubbleText = talking ? (partial || "请说话…") : liveActive && liveState.state !== "idle" ? liveState.detail || "" : "";
  const showAnswer = !!lastAnswer;
  const hasVisible = ops.length > 0 || showAnswer || (showCompanion && (state !== "idle" || !!bubbleText)) || talking || liveActive;
  useEffect(() => { if (!hasVisible) void hideWindow(); }, [hasVisible]);
  // 把可点击提示卡（回答气泡、卡片）的位置同步给 Rust，悬浮层只在光标移动到这些区域上时接收鼠标事件。
  useEffect(() => {
    const update = () => {
      const els = Array.from(document.querySelectorAll<HTMLElement>("[data-overlay-tip]"));
      const rects = els.map((el) => {
        const r = el.getBoundingClientRect();
        return [r.left, r.top, r.width, r.height];
      }).filter((r) => r[2] > 0 && r[3] > 0);
      void setOverlayHitRects(rects);
    };
    const raf = requestAnimationFrame(update);
    // 卡片有 ql-pop 入场动画（带有缩放），动画结束后再量一次，避免把缩小状态的矩形交给点击命中检测。
    const timer = window.setTimeout(update, 320);
    window.addEventListener("resize", update);
    return () => { cancelAnimationFrame(raf); clearTimeout(timer); window.removeEventListener("resize", update); };
  }, [draws, drawVisible, showAnswer, lastAnswer?.text, state, bubbleText, talking, liveActive]);
  useEffect(() => () => { void setOverlayHitRects([]); }, []);

  return (
    <Box sx={{ position: "fixed", inset: 0, pointerEvents: "none", overflow: "hidden" }}>
      {drawVisible && <DrawLayer ops={ops} map={map} onDismissCard={dismissDraw} />}
      <Box sx={{ position: "fixed", right: 56, bottom: 64, display: "flex", flexDirection: "column", alignItems: "flex-end", gap: 1.5 }}>
        {showAnswer && lastAnswer && (
          <Box data-overlay-tip className="ql-fade-up" sx={{ pointerEvents: "auto", width: 400, maxWidth: "calc(100vw - 96px)", maxHeight: "min(460px, calc(100vh - 180px))", display: "flex", flexDirection: "column", overflow: "hidden", flexShrink: 0, borderRadius: "12px", bgcolor: t.surfaceContainerLow, color: t.onSurface, boxShadow: cardShadow, border: `1px solid ${t.outlineVariant}` }}>
            <Box sx={{ flexShrink: 0, display: "flex", alignItems: "center", gap: 1, px: 2, py: 1.25, borderBottom: `1px solid ${t.outlineVariant}` }}>
              <Box sx={{ width: 20, height: 20, borderRadius: "50%", bgcolor: t.primary, color: t.onPrimary, display: "flex", alignItems: "center", justifyContent: "center", fontSize: 11, fontWeight: 600 }}>落</Box>
              <Typography sx={{ fontSize: 13, fontWeight: 600 }}>小落</Typography>
              <Box sx={{ flex: 1 }} />
              <Box component="button" type="button" onClick={dismissAnswer} aria-label="关闭回答" title="关闭" sx={{ width: 26, height: 26, border: "none", background: "none", cursor: "pointer", color: t.onSurfaceVariant, fontSize: 18, lineHeight: 1, borderRadius: "6px", display: "flex", alignItems: "center", justifyContent: "center", transition: "background-color 160ms, color 160ms", "&:hover": { bgcolor: t.surfaceContainerHigh, color: t.onSurface } }}>×</Box>
            </Box>
            <Box sx={{ flex: 1, minHeight: 0, overflowY: "auto", overscrollBehavior: "contain", px: 2, pt: 1.5, pb: 2.5 }}>
              <Typography sx={{ fontSize: 14, lineHeight: 1.75, whiteSpace: "pre-wrap", wordBreak: "break-word" }}>{lastAnswer.text}</Typography>
            </Box>
          </Box>
        )}
        {showCompanion && state !== "idle" && bubbleText && (
          <Box sx={{ maxWidth: 300, px: 1.5, py: 1.25, borderRadius: "10px", bgcolor: t.surfaceContainerLow, color: t.onSurface, boxShadow: cardShadow, border: `1px solid ${t.outlineVariant}` }}>
            <Typography sx={{ fontSize: 13.5, lineHeight: 1.55 }}>{bubbleText}</Typography>
          </Box>
        )}
        {showCompanion && state !== "idle" && <Companion state={state} color={color} />}
      </Box>
    </Box>
  );
}
