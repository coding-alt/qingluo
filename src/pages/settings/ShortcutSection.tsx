import { Box, Card, Typography } from "@mui/material";
import { useTheme } from "@mui/material/styles";
import { useApp } from "../../store";
import { ShortcutRecorder } from "../../components/ShortcutRecorder";
import { SectionTitle } from "./GeneralSection";

export function ShortcutSection() {
  const theme = useTheme();
  const t = theme.tokens;
  const config = useApp((s) => s.config);
  const boot = useApp((s) => s.boot);
  const updateConfig = useApp((s) => s.updateConfig);
  if (!config) return null;
  return (
    <Box>
      <SectionTitle title="快捷键" />
      <Card sx={{ p: 2.5 }}>
        <ShortcutRecorder value={config.shortcut} os={boot?.os || "macos"} onChange={(combo) => void updateConfig({ shortcut: combo })} />
        {boot?.shortcutError && <Typography sx={{ fontSize: 13, color: t.error, mt: 1.5 }}>{boot.shortcutError}</Typography>}
        <Typography sx={{ fontSize: 13, color: t.onSurfaceVariant, mt: 1.5 }}>连按两次 Esc 可随时停止。</Typography>
      </Card>
    </Box>
  );
}
