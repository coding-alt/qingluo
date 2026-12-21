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
    <Box className="ql-fade-up" sx={{ mt: 2, p: 1.75, borderRadius: "10px", bgcolor: t.primaryContainer, color: t.onSurface, border: `1px solid ${t.primary}26` }}>
      <Box sx={{ display: "flex", alignItems: "center", gap: 1, mb: 1 }}>
        <Box sx={{ width: 20, height: 20, borderRadius: "50%", bgcolor: t.primary, color: t.onPrimary, display: "flex", alignItems: "center", justifyContent: "center", fontSize: 11, fontWeight: 600 }}>落</Box>
        <Typography sx={{ fontSize: 12.5, fontWeight: 600, letterSpacing: "0.02em", color: t.primary }}>小落</Typography>
        <Box sx={{ flex: 1 }} />
        {copied && <Typography sx={{ fontSize: 12, color: t.primary }}>已复制</Typography>}
        <Tooltip title="复制"><IconButton size="small" onClick={() => void copy()} sx={{ color: t.onSurfaceVariant, width: 28, height: 28, "&:hover": { color: t.primary, bgcolor: `${t.primary}14` } }}><ContentCopyRoundedIcon sx={{ fontSize: 16 }} /></IconButton></Tooltip>
        {ttsEnabled && <Tooltip title="朗读"><IconButton size="small" onClick={() => void speak()} sx={{ color: t.onSurfaceVariant, width: 28, height: 28, "&:hover": { color: t.primary, bgcolor: `${t.primary}14` } }}><RecordVoiceOverRoundedIcon sx={{ fontSize: 16 }} /></IconButton></Tooltip>}
      </Box>
      <Typography className="selectable" sx={{ fontSize: 14.5, lineHeight: 1.75, whiteSpace: "pre-wrap", wordBreak: "break-word" }}>{text}</Typography>
    </Box>
  );
}
