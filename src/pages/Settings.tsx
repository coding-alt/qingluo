import { Box, List, ListItemButton, ListItemIcon, ListItemText, Typography } from "@mui/material";
import TuneRoundedIcon from "@mui/icons-material/TuneRounded";
import AutoAwesomeRoundedIcon from "@mui/icons-material/AutoAwesomeRounded";
import MicRoundedIcon from "@mui/icons-material/MicRounded";
import ShieldRoundedIcon from "@mui/icons-material/ShieldRounded";
import KeyboardRoundedIcon from "@mui/icons-material/KeyboardRounded";
import LockRoundedIcon from "@mui/icons-material/LockRounded";
import InfoRoundedIcon from "@mui/icons-material/InfoRounded";
import { useTheme } from "@mui/material/styles";
import { useApp } from "../store";
import { GeneralSection } from "./settings/GeneralSection";
import { ModelsSection } from "./settings/ModelsSection";
import { VoiceSection } from "./settings/VoiceSection";
import { SafetySection } from "./settings/SafetySection";
import { ShortcutSection } from "./settings/ShortcutSection";
import { PrivacySection } from "./settings/PrivacySection";
import { AboutSection } from "./settings/AboutSection";

const SECTIONS = [
  { key: "models", label: "模型", icon: <AutoAwesomeRoundedIcon /> },
  { key: "voice", label: "语音", icon: <MicRoundedIcon /> },
  { key: "general", label: "通用", icon: <TuneRoundedIcon /> },
  { key: "safety", label: "安全", icon: <ShieldRoundedIcon /> },
  { key: "shortcut", label: "快捷键", icon: <KeyboardRoundedIcon /> },
  { key: "privacy", label: "数据", icon: <LockRoundedIcon /> },
  { key: "about", label: "关于", icon: <InfoRoundedIcon /> },
];

export function Settings() {
  const theme = useTheme();
  const t = theme.tokens;
  const section = useApp((s) => s.settingsSection);
  const setSection = useApp((s) => s.setSettingsSection);
  return (
    <Box sx={{ height: "100%", display: "flex", minHeight: 0 }}>
      <Box sx={{ width: 196, flexShrink: 0, bgcolor: t.surfaceContainerLow, borderRight: `1px solid ${t.outlineVariant}`, py: 2.25, px: 1, overflowY: "auto" }}>
        <Typography sx={{ px: 1.5, pb: 1, fontSize: 12, fontWeight: 500, color: t.outline }}>设置</Typography>
        <List sx={{ p: 0, display: "flex", flexDirection: "column", gap: 0.25 }}>
          {SECTIONS.map((s) => {
            const active = section === s.key;
            return (
              <ListItemButton key={s.key} selected={active} onClick={() => setSection(s.key)} sx={{ height: 40, px: 1.25, gap: 1.25, borderRadius: "8px" }}>
                <ListItemIcon sx={{ minWidth: 0, color: active ? t.primary : t.onSurfaceVariant, display: "flex", "& svg": { fontSize: 18 } }}>{s.icon}</ListItemIcon>
                <ListItemText primary={s.label} slotProps={{ primary: { sx: { fontSize: 13.5, fontWeight: active ? 500 : 400, color: active ? t.primary : t.onSurface } } }} />
              </ListItemButton>
            );
          })}
        </List>
      </Box>
      <Box sx={{ flex: 1, overflowY: "auto", px: 4, py: 3, minWidth: 0 }}>
        <Box sx={{ maxWidth: 820, mx: "auto", pb: 5 }}>
          {section === "models" && <ModelsSection />}
          {section === "voice" && <VoiceSection />}
          {section === "general" && <GeneralSection />}
          {section === "safety" && <SafetySection />}
          {section === "shortcut" && <ShortcutSection />}
          {section === "privacy" && <PrivacySection />}
          {section === "about" && <AboutSection />}
        </Box>
      </Box>
    </Box>
  );
}
