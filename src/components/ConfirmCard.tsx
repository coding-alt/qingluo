import { useEffect, useState } from "react";
import { Box, Button, LinearProgress, Typography } from "@mui/material";
import SendRoundedIcon from "@mui/icons-material/SendRounded";
import DeleteOutlineRoundedIcon from "@mui/icons-material/DeleteOutlineRounded";
import PaymentsRoundedIcon from "@mui/icons-material/PaymentsRounded";
import KeyRoundedIcon from "@mui/icons-material/KeyRounded";
import SettingsApplicationsRoundedIcon from "@mui/icons-material/SettingsApplicationsRounded";
import HelpOutlineRoundedIcon from "@mui/icons-material/HelpOutlineRounded";
import { useTheme } from "@mui/material/styles";
import type { ConfirmRequest } from "../types";

function iconFor(category: string) {
  switch (category) {
    case "send": return <SendRoundedIcon />;
    case "delete": return <DeleteOutlineRoundedIcon />;
    case "payment": return <PaymentsRoundedIcon />;
    case "credentials": return <KeyRoundedIcon />;
    case "system": return <SettingsApplicationsRoundedIcon />;
    default: return <HelpOutlineRoundedIcon />;
  }
}

/** Shared countdown hook: returns remaining milliseconds until expiresAtMs. */
export function useCountdown(expiresAtMs: number, totalS: number) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), 200);
    return () => window.clearInterval(id);
  }, [expiresAtMs]);
  const remaining = Math.max(0, expiresAtMs - now);
  const fraction = Math.max(0, Math.min(1, remaining / (totalS * 1000)));
  return { remaining, seconds: Math.ceil(remaining / 1000), fraction };
}

export function ConfirmCard({ request, onResolve, totalS = 30 }: { request: ConfirmRequest; onResolve: (id: string, approved: boolean, reason?: string) => void; totalS?: number }) {
  const theme = useTheme();
  const t = theme.tokens;
  const { seconds, fraction } = useCountdown(request.expiresAtMs, totalS);
  const [busy, setBusy] = useState(false);
  const resolve = (approved: boolean, reason?: string) => {
    if (busy) return;
    setBusy(true);
    onResolve(request.id, approved, reason);
  };
  const payment = request.category === "payment";
  const accent = payment ? t.error : t.tertiary;
  const container = payment ? t.errorContainer : t.tertiaryContainer;
  return (
    <Box role="alertdialog" aria-label={`需要确认：${request.title}`} className="ql-fade-up" sx={{ p: 2, borderRadius: "10px", bgcolor: container, color: t.onSurface, border: `1px solid ${accent}55` }}>
      <Box sx={{ display: "flex", gap: 1.5, alignItems: "flex-start" }}>
        <Box sx={{ width: 36, height: 36, borderRadius: "8px", bgcolor: accent, color: "#FFFFFF", display: "flex", alignItems: "center", justifyContent: "center", flexShrink: 0 }}>{iconFor(request.category)}</Box>
        <Box sx={{ flex: 1, minWidth: 0 }}>
          <Typography sx={{ fontSize: 15, fontWeight: 600, lineHeight: 1.4 }}>{request.title}</Typography>
          <Typography sx={{ fontSize: 13, color: t.onSurfaceVariant, mt: 0.25 }}>{request.detail}</Typography>
        </Box>
        <Box sx={{ textAlign: "center", flexShrink: 0 }}>
          <Box className="ql-mono" sx={{ fontSize: 20, fontWeight: 600, color: accent, lineHeight: 1 }}>{seconds}</Box>
          <Typography sx={{ fontSize: 11, color: t.onSurfaceVariant, mt: 0.25 }}>秒后取消</Typography>
        </Box>
      </Box>
      <LinearProgress variant="determinate" value={fraction * 100} sx={{ mt: 1.5, bgcolor: `${accent}22`, "& .MuiLinearProgress-bar": { bgcolor: accent } }} />
      <Box sx={{ display: "flex", justifyContent: "flex-end", gap: 1, mt: 1.75 }}>
        <Button size="small" variant="outlined" disabled={busy} onClick={() => resolve(false, "你点击了「取消」")}>取消</Button>
        <Button size="small" variant="contained" disabled={busy} onClick={() => resolve(true)} sx={{ bgcolor: accent, color: "#FFFFFF", "&:hover": { bgcolor: accent, filter: "brightness(0.94)", backgroundColor: accent } }}>
          {payment ? "确认支付" : "确认"}
        </Button>
      </Box>
    </Box>
  );
}
