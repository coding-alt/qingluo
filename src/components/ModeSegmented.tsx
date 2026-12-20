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
  return (
    <Box role="radiogroup" aria-label="运行模式" sx={{ display: "inline-flex", p: 0.5, gap: 0.5, borderRadius: "999px", bgcolor: t.surfaceContainer, border: `1px solid ${t.outlineVariant}`, opacity: busy ? 0.6 : 1 }}>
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
                  display: "flex", alignItems: "center", gap: 0.75, px: 1.75, height: 34, borderRadius: "999px", fontSize: 13.5, fontWeight: 650,
                  color: selected ? t.onPrimary : t.onSurfaceVariant, bgcolor: selected ? t.primary : "transparent", transition: "background-color 200ms, color 200ms",
                  "&:hover": { bgcolor: selected ? t.primary : t.surfaceContainerHigh }, "&.Mui-disabled": { color: t.outline },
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
