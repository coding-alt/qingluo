import { useState } from "react";
import { Box, IconButton, Tooltip, Typography } from "@mui/material";
import ContentCopyRoundedIcon from "@mui/icons-material/ContentCopyRounded";
import RecordVoiceOverRoundedIcon from "@mui/icons-material/RecordVoiceOverRounded";
import { useTheme } from "@mui/material/styles";
import { api } from "../api";
import { useApp } from "../store";
import type { Task } from "../types";

export function AnswerCard({ text }: { task: Task; text: string }) {
  const theme = useTheme();
  const t = theme.tokens;
  const toast = useApp((s) => s.toast);
  const ttsEnabled = useApp((s) => s.config?.tts.enabled);
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    try { await navigator.clipboard.writeText(text); setCopied(true); window.setTimeout(() => setCopied(false), 1600); }
    catch { toast("warn", "复制失败"); }
  };
  const speak = async () => {
    try { await api.ttsPreview(text); } catch (e) { toast("error", String(e)); }
  };
  return (
    <Box className="ql-fade-up" sx={{ mt: 2, p: 2, borderRadius: "16px", bgcolor: t.primaryContainer, color: t.onPrimaryContainer, border: `1px solid ${t.primary}55` }}>
      <Box sx={{ display: "flex", alignItems: "center", gap: 1, mb: 0.5 }}>
        <Box sx={{ width: 22, height: 22, borderRadius: "50%", bgcolor: t.primary, color: t.onPrimary, display: "flex", alignItems: "center", justifyContent: "center", fontSize: 12, fontWeight: 800 }}>落</Box>
        <Typography sx={{ fontSize: 12, fontWeight: 700, letterSpacing: "0.04em", opacity: 0.85 }}>小落</Typography>
        <Box sx={{ flex: 1 }} />
        {copied && <Typography sx={{ fontSize: 12 }}>已复制</Typography>}
        <Tooltip title="复制"><IconButton size="small" onClick={() => void copy()} sx={{ color: t.onPrimaryContainer }}><ContentCopyRoundedIcon sx={{ fontSize: 17 }} /></IconButton></Tooltip>
        {ttsEnabled && <Tooltip title="朗读"><IconButton size="small" onClick={() => void speak()} sx={{ color: t.onPrimaryContainer }}><RecordVoiceOverRoundedIcon sx={{ fontSize: 17 }} /></IconButton></Tooltip>}
      </Box>
      <Typography className="selectable" sx={{ fontSize: 15.5, lineHeight: 1.7, fontWeight: 500, whiteSpace: "pre-wrap" }}>{text}</Typography>
    </Box>
  );
}
