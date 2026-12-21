import { Box, ButtonBase, Tooltip } from "@mui/material";
import VisibilityRoundedIcon from "@mui/icons-material/VisibilityRounded";
import WebAssetRoundedIcon from "@mui/icons-material/WebAssetRounded";
import AdsClickRoundedIcon from "@mui/icons-material/AdsClickRounded";
import SchoolRoundedIcon from "@mui/icons-material/SchoolRounded";
import LockRoundedIcon from "@mui/icons-material/LockRounded";
import { useTheme } from "@mui/material/styles";
import { useApp } from "../store";
import { MODE_DESC, MODE_LABEL, type Mode } from "../types";

const MODES: { key: Mode; icon: React.ReactNode }[] = [
  { key: "dry-run", icon: <VisibilityRoundedIcon sx={{ fontSize: 17 }} /> },
  { key: "background", icon: <WebAssetRoundedIcon sx={{ fontSize: 17 }} /> },
  { key: "drive", icon: <AdsClickRoundedIcon sx={{ fontSize: 17 }} /> },
  { key: "guide", icon: <SchoolRoundedIcon sx={{ fontSize: 17 }} /> },
];

export function ModeSegmented() {
  const theme = useTheme();
  const t = theme.tokens;
  const mode = useApp((s) => s.mode);
  const setMode = useApp((s) => s.setMode);
  const config = useApp((s) => s.config);
  const setSettingsSection = useApp((s) => s.setSettingsSection);
  const toast = useApp((s) => s.toast);
  const active = useApp((s) => s.activeTask);
  const busy = !!active && !["done", "failed", "stopped"].includes(active.status);
  const driveAllowed = !!config?.driveAllowed;
  const dark = theme.palette.mode === "dark";
  return (
    <Box role="radiogroup" aria-label="运行模式" sx={{ display: "inline-flex", p: "3px", gap: "2px", borderRadius: "8px", bgcolor: t.surfaceContainerHigh, opacity: busy ? 0.6 : 1 }}>
      {MODES.map((m) => {
        const selected = mode === m.key;
        const locked = m.key === "drive" && !driveAllowed;
        return (
          <Tooltip key={m.key} title={locked ? "请先允许接管" : MODE_DESC[m.key]}>
            <span>
              <ButtonBase
                role="radio"
                aria-checked={selected}
                disabled={busy}
                onClick={() => {
                  if (locked) {
                    setSettingsSection("safety");
                    toast("info", "请先在「安全」中允许接管。");
                    return;
                  }
                  void setMode(m.key);
                }}
                sx={{
                  display: "flex", alignItems: "center", gap: 0.75, px: 1.75, height: 32, borderRadius: "6px", fontSize: 13, fontWeight: selected ? 600 : 400,
                  color: selected ? t.primary : t.onSurfaceVariant, bgcolor: selected ? t.surfaceContainerLowest : "transparent",
                  boxShadow: selected ? (dark ? "0 1px 2px rgba(0,0,0,0.35)" : "0 1px 3px rgba(0,0,0,0.10)") : "none",
                  transition: "background-color 160ms, color 160ms, box-shadow 160ms",
                  "&:hover": { color: selected ? t.primary : t.onSurface, bgcolor: selected ? t.surfaceContainerLowest : (dark ? "rgba(255,255,255,0.04)" : "rgba(0,0,0,0.03)") },
                  "&.Mui-disabled": { color: t.outline },
                }}
              >
                {locked ? <LockRoundedIcon sx={{ fontSize: 15 }} /> : m.icon}
                {MODE_LABEL[m.key]}
              </ButtonBase>
            </span>
          </Tooltip>
        );
      })}
    </Box>
  );
}
