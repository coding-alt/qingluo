import { Box, Card, ToggleButton, ToggleButtonGroup, Switch, Typography } from "@mui/material";
import { useTheme } from "@mui/material/styles";
import { useApp } from "../../store";

export function SectionTitle({ title, desc }: { title: string; desc?: string }) {
  const theme = useTheme();
  return (
    <Box sx={{ mb: 2.5 }}>
      <Typography component="h1" sx={{ fontSize: 20, fontWeight: 600, lineHeight: 1.4 }}>{title}</Typography>
      {desc && <Typography sx={{ color: theme.tokens.onSurfaceVariant, mt: 0.5, fontSize: 13 }}>{desc}</Typography>}
    </Box>
  );
}

export function Row({ title, desc, children }: { title: string; desc?: string; children: React.ReactNode }) {
  const theme = useTheme();
  const t = theme.tokens;
  return (
    <Box sx={{ display: "flex", alignItems: "center", gap: 2, py: 1.75, borderBottom: `1px solid ${t.outlineVariant}`, "&:last-child": { borderBottom: "none", pb: 0.5 }, "&:first-of-type": { pt: 0.5 } }}>
      <Box sx={{ flex: 1, minWidth: 0 }}>
        <Typography sx={{ fontWeight: 500, fontSize: 14 }}>{title}</Typography>
        {desc && <Typography sx={{ fontSize: 12.5, color: t.onSurfaceVariant, mt: 0.5 }}>{desc}</Typography>}
      </Box>
      <Box sx={{ flexShrink: 0, display: "flex", alignItems: "center", gap: 1 }}>{children}</Box>
    </Box>
  );
}

export function GeneralSection() {
  const theme = useTheme();
  const t = theme.tokens;
  const config = useApp((s) => s.config);
  const updateConfig = useApp((s) => s.updateConfig);
  if (!config) return null;
  return (
    <Box>
      <SectionTitle title="通用" />
      <Card sx={{ p: 2.5, mb: 2 }}>
        <Row title="外观">
          <ToggleButtonGroup exclusive size="small" value={config.theme} onChange={(_, v) => v && void updateConfig({ theme: v })}>
            <ToggleButton value="system" sx={{ px: 1.5 }}>跟随系统</ToggleButton>
            <ToggleButton value="light" sx={{ px: 1.5 }}>浅色</ToggleButton>
            <ToggleButton value="dark" sx={{ px: 1.5 }}>深色</ToggleButton>
          </ToggleButtonGroup>
        </Row>
        <Row title="开机自动启动">
          <Switch checked={config.autostart} onChange={(e) => void updateConfig({ autostart: e.target.checked })} inputProps={{ "aria-label": "开机自动启动" }} />
        </Row>
      </Card>
      <Card sx={{ p: 2.5 }}>
        <Row title="显示小落">
          <Switch checked={config.showCompanion} onChange={(e) => void updateConfig({ showCompanion: e.target.checked })} />
        </Row>
        <Row title="显示屏幕标注">
          <Switch checked={config.drawVisible} onChange={(e) => void updateConfig({ drawVisible: e.target.checked })} />
        </Row>
      </Card>
    </Box>
  );
}
