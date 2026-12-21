import { Box } from "@mui/material";
import { useTheme } from "@mui/material/styles";
import { closeMain, minimizeMain, toggleMaximizeMain } from "../api";

/** 当前是否为 macOS：macOS 的红黄绿按钮在左上角，Windows 的标准按钮在右上角。 */
export function isMacPlatform(): boolean {
  if (typeof navigator === "undefined") return true;
  return /Mac|iPhone|iPad/i.test(navigator.platform || "") || /Macintosh/i.test(navigator.userAgent || "");
}

/** macOS 风格红黄绿三色圆点（关闭 / 最小化 / 最大化），悬停时显示符号；符号用 SVG 绘制，保证在圆点里精确居中。 */
function MacGlyph({ kind }: { kind: "close" | "min" | "zoom" }) {
  const stroke = { fill: "none", stroke: "currentColor", strokeWidth: 1.35, strokeLinecap: "round" as const };
  return (
    <svg width={12} height={12} viewBox="0 0 12 12" aria-hidden style={{ display: "block", position: "absolute", inset: 0 }}>
      {kind === "close" && <path d="M4.05 4.05 L7.95 7.95 M7.95 4.05 L4.05 7.95" {...stroke} />}
      {kind === "min" && <path d="M3.3 6 H8.7" {...stroke} />}
      {kind === "zoom" && (
        <>
          <path d="M7.15 2.75 L9.25 2.75 L9.25 4.85 Z" fill="currentColor" stroke="currentColor" strokeWidth={0.5} strokeLinejoin="round" />
          <path d="M4.85 9.25 L2.75 9.25 L2.75 7.15 Z" fill="currentColor" stroke="currentColor" strokeWidth={0.5} strokeLinejoin="round" />
        </>
      )}
    </svg>
  );
}

function MacTrafficLights() {
  const item = (color: string, kind: "close" | "min" | "zoom", glyphColor: string, label: string, onClick: () => void) => (
    <Box
      component="button"
      type="button"
      aria-label={label}
      title={label}
      onClick={onClick}
      sx={{
        position: "relative",
        width: 12,
        height: 12,
        p: 0,
        m: 0,
        borderRadius: "50%",
        border: "none",
        bgcolor: color,
        color: glyphColor,
        cursor: "default",
        display: "block",
        boxShadow: "inset 0 0 0 0.5px rgba(0,0,0,0.18)",
        "& svg": { opacity: 0, transition: "opacity 120ms" },
        "&:active": { filter: "brightness(0.82)" },
      }}
    >
      <MacGlyph kind={kind} />
    </Box>
  );
  return (
    <Box
      role="group"
      aria-label="窗口控制"
      sx={{
        display: "flex",
        alignItems: "center",
        gap: "8px",
        "&:hover svg": { opacity: 1 },
      }}
    >
      {item("#FF5F57", "close", "#5c0000", "关闭", () => void closeMain())}
      {item("#FEBC2E", "min", "#7a4b00", "最小化", () => void minimizeMain())}
      {item("#28C840", "zoom", "#0b5a14", "最大化", () => void toggleMaximizeMain())}
    </Box>
  );
}

function WinGlyph({ d, size = 10 }: { d: string; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 10 10" aria-hidden style={{ display: "block" }}>
      <path d={d} stroke="currentColor" strokeWidth={1} fill="none" shapeRendering="crispEdges" />
    </svg>
  );
}

/** Windows 风格标题栏按钮（最小化 / 最大化 / 关闭），位于右上角。 */
function WinCaptionButtons() {
  const theme = useTheme();
  const t = theme.tokens;
  const dark = theme.palette.mode === "dark";
  const btn = {
    width: 46,
    height: "100%",
    p: 0,
    m: 0,
    border: "none",
    borderRadius: 0,
    bgcolor: "transparent",
    color: t.onSurface,
    cursor: "default",
    display: "flex",
    alignItems: "center",
    justifyContent: "center",
    transition: "background-color 100ms",
  };
  return (
    <Box role="group" aria-label="窗口控制" sx={{ display: "flex", alignItems: "stretch", height: "100%" }}>
      <Box component="button" type="button" aria-label="最小化" title="最小化" onClick={() => void minimizeMain()} sx={{ ...btn, "&:hover": { bgcolor: dark ? "rgba(255,255,255,0.08)" : "rgba(0,0,0,0.06)" } }}>
        <WinGlyph d="M0 5.5 H10" />
      </Box>
      <Box component="button" type="button" aria-label="最大化" title="最大化" onClick={() => void toggleMaximizeMain()} sx={{ ...btn, "&:hover": { bgcolor: dark ? "rgba(255,255,255,0.08)" : "rgba(0,0,0,0.06)" } }}>
        <WinGlyph d="M0.5 0.5 H9.5 V9.5 H0.5 Z" />
      </Box>
      <Box component="button" type="button" aria-label="关闭" title="关闭" onClick={() => void closeMain()} sx={{ ...btn, "&:hover": { bgcolor: "#C42B1C", color: "#FFFFFF" }, "&:active": { bgcolor: "#C42B1C", color: "#FFFFFF", opacity: 0.85 } }}>
        <WinGlyph d="M0.5 0.5 L9.5 9.5 M9.5 0.5 L0.5 9.5" />
      </Box>
    </Box>
  );
}

/**
 * 最顶部标题栏：只放窗口控制按钮，不放 Logo、状态或模型信息。
 * 整条标题栏为拖动区（data-tauri-drag-region），双击切换最大化。
 * macOS：左上角红黄绿三圆点，栏高 40px；Windows：右上角标准按钮，栏高 36px。
 */
export function TitleBar() {
  const theme = useTheme();
  const t = theme.tokens;
  const mac = isMacPlatform();
  return (
    <Box
      data-tauri-drag-region
      onDoubleClick={() => void toggleMaximizeMain()}
      sx={{
        height: mac ? 42 : 38,
        flexShrink: 0,
        display: "flex",
        alignItems: "center",
        justifyContent: mac ? "flex-start" : "flex-end",
        pl: mac ? "20px" : 0,
        bgcolor: t.surface,
        userSelect: "none",
        WebkitUserSelect: "none",
      }}
    >
      {mac ? <MacTrafficLights /> : <WinCaptionButtons />}
    </Box>
  );
}

/** 启动中 / 启动失败时使用同一个标题栏，保证任何状态都能移动、最小化、最大化和关闭窗口。 */
export function SimpleBar() {
  return <TitleBar />;
}
