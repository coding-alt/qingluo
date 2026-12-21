import { Box, Typography } from "@mui/material";
import CheckRoundedIcon from "@mui/icons-material/CheckRounded";
import CloseRoundedIcon from "@mui/icons-material/CloseRounded";
import BlockRoundedIcon from "@mui/icons-material/BlockRounded";
import RadioButtonUncheckedRoundedIcon from "@mui/icons-material/RadioButtonUncheckedRounded";
import { useTheme } from "@mui/material/styles";
import type { StepRecord } from "../types";

function StepIcon({ status }: { status: StepRecord["status"] }) {
  const theme = useTheme();
  const t = theme.tokens;
  const base = { fontSize: 15 };
  switch (status) {
    case "done": return <CheckRoundedIcon sx={{ ...base, color: t.success }} />;
    case "failed": return <CloseRoundedIcon sx={{ ...base, color: t.error }} />;
    case "cancelled": return <BlockRoundedIcon sx={{ ...base, color: t.outline }} />;
    case "running": return <Box sx={{ width: 11, height: 11, borderRadius: "50%", border: `1.5px solid ${t.primary}`, borderTopColor: "transparent", animation: "ql-spin 0.9s linear infinite" }} />;
    default: return <RadioButtonUncheckedRoundedIcon sx={{ ...base, color: t.outline }} />;
  }
}

export function StepTimeline({ steps, max = 40 }: { steps: StepRecord[]; max?: number }) {
  const theme = useTheme();
  const t = theme.tokens;
  if (steps.length === 0) return null;
  const shown = steps.slice(-max);
  return (
    <Box component="ol" sx={{ listStyle: "none", m: 0, p: 0, display: "flex", flexDirection: "column" }}>
      {shown.map((s, i) => {
        const last = i === shown.length - 1;
        const label = (s.text && s.text.trim()) || (s.detail && s.detail.trim()) || "";
        const iconBg = s.status === "running" ? t.primaryContainer : s.status === "done" ? t.successContainer : s.status === "failed" ? t.errorContainer : t.surfaceContainerHigh;
        return (
          <Box component="li" key={`${s.id}-${s.idx}`} className="ql-fade-up" sx={{ display: "flex", gap: 1.25, position: "relative" }}>
            <Box sx={{ display: "flex", flexDirection: "column", alignItems: "center", width: 20, flexShrink: 0 }}>
              <Box sx={{ width: 20, height: 20, borderRadius: "50%", display: "flex", alignItems: "center", justifyContent: "center", bgcolor: iconBg, zIndex: 1 }}>
                <StepIcon status={s.status} />
              </Box>
              {!last && <Box sx={{ width: 1.5, flex: 1, minHeight: 12, bgcolor: t.outlineVariant }} />}
            </Box>
            <Box sx={{ pt: "1px", pb: last ? 0 : 1.5, minWidth: 0 }}>
              <Typography className="selectable" sx={{ fontSize: 13.5, lineHeight: 1.55, color: s.status === "failed" ? t.error : s.status === "cancelled" ? t.outline : t.onSurface, wordBreak: "break-word", textDecoration: s.status === "cancelled" ? "line-through" : "none" }}>
                {label}
              </Typography>
              {s.detail && s.detail.trim() && s.detail.trim() !== label && (
                <Typography className="selectable" sx={{ fontSize: 12, lineHeight: 1.5, color: s.status === "failed" ? t.error : t.onSurfaceVariant, wordBreak: "break-word", mt: 0.25 }}>
                  {s.detail}
                </Typography>
              )}
            </Box>
          </Box>
        );
      })}
    </Box>
  );
}
