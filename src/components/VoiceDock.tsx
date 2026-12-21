import { Box, Button, Typography } from "@mui/material";
import GraphicEqRoundedIcon from "@mui/icons-material/GraphicEqRounded";
import StopRoundedIcon from "@mui/icons-material/StopRounded";
import { useTheme } from "@mui/material/styles";
import { useApp } from "../store";

const LIVE_LABELS: Record<string, string> = {
  connecting: "连接中…",
  listening: "正在聆听…",
  transcript: "实时对话",
  thinking: "思考中…",
  speaking: "正在说话…",
  tool: "处理中…",
  interrupted: "已打断",
  error: "出错了",
};

/** 不占文档流的语音状态浮条：长按说话与实时对话都显示在主内容区底部。 */
export function VoiceDock() {
  const theme = useTheme();
  const t = theme.tokens;
  const talking = useApp((s) => s.talking);
  const partial = useApp((s) => s.partial);
  const config = useApp((s) => s.config);
  const liveActive = useApp((s) => s.liveActive);
  const liveState = useApp((s) => s.liveState);
  const stopTalk = useApp((s) => s.stopTalk);
  const stopLive = useApp((s) => s.stopLive);
  if (!talking && !liveActive) return null;
  const dark = theme.palette.mode === "dark";
  const dockShadow = dark ? "0 8px 24px rgba(0,0,0,0.45)" : "0 6px 24px rgba(0,0,0,0.12)";
  return (
    <Box
      role="status"
      aria-live="polite"
      sx={{
        position: "absolute",
        left: "50%",
        bottom: 24,
        transform: "translateX(-50%)",
        zIndex: 20,
        maxWidth: "min(720px, calc(100% - 48px))",
        width: "max-content",
        display: "flex",
        flexDirection: "column",
        gap: 1.25,
        pointerEvents: "none",
      }}
    >
      {talking && (
        <Box sx={{ display: "flex", alignItems: "center", gap: 1.5, p: 1.5, pl: 1.75, borderRadius: "12px", bgcolor: t.surfaceContainerLowest, border: `1px solid ${t.primary}55`, boxShadow: dockShadow, pointerEvents: "auto" }}>
          <Box sx={{ width: 32, height: 32, borderRadius: "8px", bgcolor: t.primaryContainer, color: t.primary, display: "flex", alignItems: "center", justifyContent: "center", flexShrink: 0 }}>
            <GraphicEqRoundedIcon sx={{ fontSize: 19 }} />
          </Box>
          <Box sx={{ flex: 1, minWidth: 0 }}>
            <Typography sx={{ fontWeight: 600, fontSize: 13, color: t.primary }}>正在聆听…</Typography>
            <Typography sx={{ fontSize: 13.5, mt: 0.25, color: partial ? t.onSurface : t.outline, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{partial || "请说话"}</Typography>
          </Box>
          <Button size="small" variant="outlined" onClick={() => void stopTalk()} sx={{ flexShrink: 0 }}>停止</Button>
        </Box>
      )}
      {liveActive && (
        <Box sx={{ display: "flex", alignItems: "center", gap: 1.5, p: 1.5, pl: 1.75, borderRadius: "12px", bgcolor: t.surfaceContainerLowest, color: t.onSurface, border: `1px solid ${t.outlineVariant}`, boxShadow: dockShadow, pointerEvents: "auto" }}>
          <Box sx={{ width: 32, height: 32, borderRadius: "8px", bgcolor: t.primaryContainer, display: "flex", gap: "2.5px", alignItems: "center", justifyContent: "center", flexShrink: 0 }}>
            {[0, 1, 2, 3].map((i) => <Box key={i} sx={{ width: 2.5, height: 14, borderRadius: "8px", bgcolor: t.primary, animation: `ql-wave 0.9s ease-in-out ${i * 0.12}s infinite` }} />)}
          </Box>
          <Box sx={{ flex: 1, minWidth: 0 }}>
            <Typography sx={{ fontWeight: 600, fontSize: 13, color: liveState.state === "error" ? t.error : t.onSurface }}>{liveState.state === "transcript" ? "实时对话" : LIVE_LABELS[liveState.state] || "实时对话"}</Typography>
            {liveState.detail && <Typography sx={{ fontSize: 13, mt: 0.25, color: t.onSurfaceVariant, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{liveState.state === "transcript" || liveState.state === "listening" ? `“${liveState.detail}”` : liveState.detail}</Typography>}
          </Box>
          <Button variant="contained" color="error" size="small" startIcon={<StopRoundedIcon sx={{ fontSize: 16 }} />} onClick={() => void stopLive()} sx={{ flexShrink: 0 }}>结束</Button>
        </Box>
      )}
    </Box>
  );
}
