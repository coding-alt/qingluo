import { useRef } from "react";
import { Box, IconButton, Tooltip } from "@mui/material";
import MicRoundedIcon from "@mui/icons-material/MicRounded";
import StopRoundedIcon from "@mui/icons-material/StopRounded";
import { useTheme } from "@mui/material/styles";
import { useApp } from "../store";

/** Push-to-talk (hold) or tap-to-toggle microphone button. */
export function MicButton({ size = "medium" }: { size?: "small" | "medium" | "large" }) {
  const theme = useTheme();
  const t = theme.tokens;
  const talking = useApp((s) => s.talking);
  const config = useApp((s) => s.config);
  const startTalk = useApp((s) => s.startTalk);
  const stopTalk = useApp((s) => s.stopTalk);
  const hold = (config?.talkStyle || "hold") === "hold";
  const px = size === "large" ? 52 : size === "small" ? 32 : 40;
  const iconSize = size === "large" ? 25 : size === "small" ? 16 : 20;
  // 按住说话：用本地 ref 记录本次按下，松开时无条件结束——不依赖后端事件是否已经回到前端，
  // 避免快速点按或事件延迟时“松开了还在录音”。
  const holding = useRef(false);
  const beginHold = () => { if (!hold || holding.current) return; holding.current = true; void startTalk(); };
  const endHold = () => { if (!hold || !holding.current) return; holding.current = false; void stopTalk(); };
  return (
    <Tooltip title={hold ? "按住说话" : talking ? "点击结束" : "点击说话"}>
      <Box
        component="span"
        role="button"
        tabIndex={0}
        aria-label={talking ? "结束说话" : "开始说话"}
        aria-pressed={talking}
        onPointerDown={(e: React.PointerEvent) => {
          if (!hold) return;
          e.preventDefault();
          (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
          beginHold();
        }}
        onPointerUp={endHold}
        onPointerCancel={endHold}
        onLostPointerCapture={endHold}
        onClick={() => { if (!hold) { if (talking) void stopTalk(); else void startTalk(); } }}
        onKeyDown={(e: React.KeyboardEvent) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            if (!hold) { if (talking) void stopTalk(); else void startTalk(); }
            else if (!e.repeat) beginHold();
          }
        }}
        onKeyUp={(e: React.KeyboardEvent) => { if (e.key === " " || e.key === "Enter") endHold(); }}
        sx={{
          width: px, height: px, borderRadius: "50%", display: "inline-flex", alignItems: "center", justifyContent: "center", cursor: "pointer", position: "relative", flexShrink: 0,
          bgcolor: talking ? t.error : t.primary, color: talking ? t.onError : t.onPrimary, transition: "background-color 200ms, transform 160ms",
          boxShadow: talking ? `0 0 0 5px ${t.error}26` : "none", "&:hover": { bgcolor: talking ? t.error : t.primaryHover }, "&:active": { transform: "scale(0.96)", bgcolor: talking ? t.error : t.primaryPressed },
          "&:focus-visible": { outline: `2px solid ${t.primary}`, outlineOffset: 2 },
          ...(talking ? { animation: "ql-pulse 1.2s ease-in-out infinite" } : {}),
        }}
      >
        {talking ? <StopRoundedIcon sx={{ fontSize: iconSize }} /> : <MicRoundedIcon sx={{ fontSize: iconSize }} />}
        {talking && <Box sx={{ position: "absolute", inset: -4, borderRadius: "50%", border: `2px solid ${t.error}`, animation: "ql-halo 1.4s ease-out infinite" }} />}
      </Box>
    </Tooltip>
  );
}
