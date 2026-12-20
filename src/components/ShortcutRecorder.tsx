import { useEffect, useRef, useState } from "react";
import { Box, Button, Typography } from "@mui/material";
import { useTheme } from "@mui/material/styles";

const MODIFIERS = new Set(["Control", "Alt", "Shift", "Meta", "OS", "CapsLock", "Fn"]);

export function prettyShortcut(accel: string): string {
  return accel.split("+").map((p) => p.trim()).map((p) => {
    const l = p.toLowerCase();
    if (l === "alt") return "⌥";
    if (l === "ctrl" || l === "control") return "⌃";
    if (l === "shift") return "⇧";
    if (l === "cmd" || l === "meta" || l === "super") return "⌘";
    if (l === "space") return "空格";
    return p.length === 1 ? p.toUpperCase() : p;
  }).join(" ");
}

export function comboFromEvent(e: KeyboardEvent, os: "macos" | "windows"): { combo?: string; cancel?: boolean } {
  if (e.key === "Escape") return { cancel: true };
  if (MODIFIERS.has(e.key)) return {};
  const parts: string[] = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  if (e.metaKey) parts.push(os === "windows" ? "Super" : "Cmd");
  let key = e.key;
  if (key === " ") key = "Space";
  else if (key.length === 1) key = key.toUpperCase();
  parts.push(key);
  return { combo: parts.join("+") };
}

export function validateShortcut(combo: string): string | null {
  const parts = combo.split("+").map((p) => p.trim()).filter(Boolean);
  if (parts.length < 2) return "请同时按修饰键和普通按键。";
  const norm = parts.join("+").toLowerCase();
  const reserved = ["ctrl+space", "control+space", "cmd+space", "meta+space", "super+space", "win+space", "cmd+tab", "alt+tab", "cmd+`", "alt+f4", "ctrl+alt+delete", "cmd+q", "cmd+shift+3", "cmd+shift+4", "cmd+shift+5"];
  if (reserved.includes(norm)) return "这个组合被系统占用，请换一个。";
  return null;
}

export function ShortcutRecorder({ value, os, onChange }: { value: string; os: "macos" | "windows"; onChange: (combo: string) => void }) {
  const theme = useTheme();
  const t = theme.tokens;
  const [recording, setRecording] = useState(false);
  const [hint, setHint] = useState<string | null>(null);
  const cbRef = useRef(onChange);
  cbRef.current = onChange;
  useEffect(() => {
    if (!recording) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      const { combo, cancel } = comboFromEvent(e, os);
      if (cancel) { setRecording(false); setHint(null); return; }
      if (!combo) return;
      const err = validateShortcut(combo);
      if (err) { setHint(err); return; }
      setHint(null);
      setRecording(false);
      cbRef.current(combo);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [recording, os]);
  return (
    <Box>
      <Box sx={{ display: "flex", alignItems: "center", gap: 1.5, flexWrap: "wrap" }}>
        <Box sx={{ display: "inline-flex", alignItems: "center", justifyContent: "center", height: 44, px: 2.5, borderRadius: "12px", bgcolor: recording ? t.primaryContainer : t.surfaceContainer, border: `1.5px solid ${recording ? t.primary : t.outlineVariant}`, minWidth: 180 }}>
          <Box component="kbd" className="ql-mono" sx={{ fontSize: 15, fontWeight: 700, color: recording ? t.onPrimaryContainer : t.onSurface }}>
            {recording ? "请按下快捷键…" : prettyShortcut(value)}
          </Box>
        </Box>
        <Button variant={recording ? "outlined" : "contained"} onClick={() => { setHint(null); setRecording(!recording); }}>{recording ? "取消" : "修改"}</Button>
        <Button onClick={() => cbRef.current(os === "windows" ? "Alt+Space" : "Alt+Space")} sx={{ color: t.onSurfaceVariant }}>恢复默认</Button>
      </Box>
      {hint && <Typography sx={{ fontSize: 12.5, color: t.error, mt: 1 }}>{hint}</Typography>}
    </Box>
  );
}
