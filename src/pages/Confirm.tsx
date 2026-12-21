import { useEffect, useRef, useState } from "react";
import { Box, Button, IconButton, Typography } from "@mui/material";
import SendRoundedIcon from "@mui/icons-material/SendRounded";
import DeleteOutlineRoundedIcon from "@mui/icons-material/DeleteOutlineRounded";
import PaymentsRoundedIcon from "@mui/icons-material/PaymentsRounded";
import KeyRoundedIcon from "@mui/icons-material/KeyRounded";
import SettingsApplicationsRoundedIcon from "@mui/icons-material/SettingsApplicationsRounded";
import HelpOutlineRoundedIcon from "@mui/icons-material/HelpOutlineRounded";
import CloseRoundedIcon from "@mui/icons-material/CloseRounded";
import { useTheme } from "@mui/material/styles";
import { api, hideWindow, onCoreEvent } from "../api";
import { useApp } from "../store";
import type { ConfirmRequest, CoreEvent } from "../types";

function iconFor(category: string, size = 20) {
  const sx = { fontSize: size };
  switch (category) {
    case "send": return <SendRoundedIcon sx={sx} />;
    case "delete": return <DeleteOutlineRoundedIcon sx={sx} />;
    case "payment": return <PaymentsRoundedIcon sx={sx} />;
    case "credentials": return <KeyRoundedIcon sx={sx} />;
    case "system": return <SettingsApplicationsRoundedIcon sx={sx} />;
    default: return <HelpOutlineRoundedIcon sx={sx} />;
  }
}

export function Confirm() {
  const theme = useTheme();
  const t = theme.tokens;
  const config = useApp((s) => s.config);
  const init = useApp((s) => s.init);
  const [request, setRequest] = useState<ConfirmRequest | null>(null);
  const requestRef = useRef<ConfirmRequest | null>(null);
  const [now, setNow] = useState(Date.now());
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    void init();
    document.body.dataset.window = "confirm";
    let un: (() => void) | null = null;
    void api.pendingConfirm().then((r) => { if (r) setRequest(r); }).catch(() => undefined);
    void onCoreEvent((ev: CoreEvent) => {
      if (ev.kind === "confirm_request") setRequest(ev.request);
      if (ev.kind === "confirm_resolved" && ev.id === requestRef.current?.id) { setRequest(null); void hideWindow(); }
    }).then((u) => { un = u; });
    return () => { if (un) un(); };
    // eslint-disable-next-line
  }, []);
  useEffect(() => {
    requestRef.current = request;
    if (!request) return;
    const id = window.setInterval(() => setNow(Date.now()), 200);
    return () => window.clearInterval(id);
  }, [request]);
  useEffect(() => {
    if (request && now >= request.expiresAtMs + 600) { setRequest(null); void hideWindow(); }
  }, [now, request]);

  if (!request) return <Box sx={{ width: "100vw", height: "100vh" }} />;
  const totalS = config?.confirmTimeoutS || 30;
  const remaining = Math.max(0, request.expiresAtMs - now);
  const seconds = Math.ceil(remaining / 1000);
  const fraction = Math.max(0, Math.min(1, remaining / (totalS * 1000)));
  const payment = request.category === "payment";
  const accent = payment ? t.error : t.tertiary;
  const container = payment ? t.errorContainer : t.tertiaryContainer;
  const R = 17;
  const C = 2 * Math.PI * R;
  const reply = async (approved: boolean) => {
    if (busy) return;
    setBusy(true);
    try { await api.confirmReply(request.id, approved, approved ? "你点击了「确认」" : "你点击了「取消」"); } catch { /* ignore */ }
    setRequest(null);
    await hideWindow();
  };
  return (
    <Box sx={{ width: "100vw", height: "100vh", display: "flex", alignItems: "center", justifyContent: "center", p: "4px" }}>
      <Box role="alertdialog" aria-label={`需要确认：${request.title}`} className="ql-pop" sx={{ width: "100%", height: "100%", display: "flex", alignItems: "center", gap: 1.25, px: 1.75, borderRadius: "20px", bgcolor: container, color: t.onSurface, border: `1.5px solid ${accent}`, boxShadow: "0 12px 34px rgba(0,0,0,0.28)" }}>
        <Box sx={{ width: 40, height: 40, borderRadius: "14px", bgcolor: accent, color: payment ? t.onError : "#fff", display: "flex", alignItems: "center", justifyContent: "center", flexShrink: 0 }}>{iconFor(request.category, 21)}</Box>
        <Box sx={{ flex: 1, minWidth: 0 }}>
          <Typography sx={{ fontSize: 14.5, fontWeight: 750, lineHeight: 1.4, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{request.title}</Typography>
          <Typography sx={{ fontSize: 11.5, color: t.onSurfaceVariant, lineHeight: 1.4, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{request.detail}</Typography>
        </Box>
        <Box sx={{ position: "relative", width: 44, height: 44, flexShrink: 0 }}>
          <svg width="44" height="44" viewBox="0 0 44 44" style={{ transform: "rotate(-90deg)" }}>
            <circle cx="22" cy="22" r={R} fill="none" stroke={`${accent}33`} strokeWidth="4" />
            <circle cx="22" cy="22" r={R} fill="none" stroke={accent} strokeWidth="4" strokeLinecap="round" strokeDasharray={C} strokeDashoffset={C * (1 - fraction)} style={{ transition: "stroke-dashoffset 200ms linear" }} />
          </svg>
          <Typography className="ql-mono" sx={{ position: "absolute", inset: 0, display: "flex", alignItems: "center", justifyContent: "center", fontSize: 13, fontWeight: 800, color: accent }}>{seconds}</Typography>
        </Box>
        <Box sx={{ display: "flex", alignItems: "center", gap: 0.5, flexShrink: 0 }}>
          <IconButton size="small" onClick={() => void reply(false)} aria-label="取消" sx={{ color: t.onSurfaceVariant, width: 32, height: 32 }}><CloseRoundedIcon sx={{ fontSize: 18 }} /></IconButton>
          <Button size="small" variant="contained" disabled={busy} onClick={() => void reply(true)} sx={{ bgcolor: accent, color: payment ? t.onError : "#fff", minWidth: 0, px: 2, height: 36, fontSize: 13.5, whiteSpace: "nowrap", "&:hover": { bgcolor: accent, filter: "brightness(0.94)" } }}>{payment ? "确认支付" : "确认"}</Button>
        </Box>
      </Box>
    </Box>
  );
}
