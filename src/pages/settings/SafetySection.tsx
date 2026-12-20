import { useState } from "react";
import { Alert, Box, Button, Card, Dialog, DialogActions, DialogContent, DialogTitle, FormControlLabel, MenuItem, Radio, RadioGroup, Slider, Switch, TextField, Typography } from "@mui/material";
import RefreshRoundedIcon from "@mui/icons-material/RefreshRounded";
import { useTheme } from "@mui/material/styles";
import { useApp } from "../../store";
import { Row, SectionTitle } from "./GeneralSection";

export function SafetySection() {
  const theme = useTheme();
  const t = theme.tokens;
  const config = useApp((s) => s.config);
  const targets = useApp((s) => s.targets);
  const updateConfig = useApp((s) => s.updateConfig);
  const refresh = useApp((s) => s.refresh);
  const [driveDialog, setDriveDialog] = useState(false);
  if (!config) return null;
  return (
    <Box>
      <SectionTitle title="安全" />
      <Card sx={{ p: 2.5, mb: 2 }}>
        <Row title="操作前确认">
          <Switch checked={config.confirmations} onChange={(e) => void updateConfig({ confirmations: e.target.checked })} inputProps={{ "aria-label": "操作前确认" }} />
        </Row>
        <Row title={`确认等待：${config.confirmTimeoutS} 秒`}>
          {config.confirmations ? (
            <Slider value={config.confirmTimeoutS} min={5} max={120} step={5} onChange={(_, v) => void updateConfig({ confirmTimeoutS: v as number })} valueLabelDisplay="auto" sx={{ width: 180 }} aria-label="确认等待时间" />
          ) : <Typography sx={{ fontSize: 12.5, color: t.outline }}>已关闭</Typography>}
        </Row>
        {!config.confirmations && <Alert severity="warning" sx={{ mt: 1, borderRadius: "12px" }}>关闭后，发送、删除、支付等操作会直接执行。</Alert>}
        <Row title="允许接管">
          <Switch checked={config.driveAllowed} onChange={(e) => { if (e.target.checked) setDriveDialog(true); else void updateConfig({ driveAllowed: false }); }} inputProps={{ "aria-label": "允许接管" }} />
        </Row>
      </Card>

      <Card sx={{ p: 2.5 }}>
        <Typography sx={{ fontWeight: 650, fontSize: 14.5, mb: 1 }}>屏幕范围</Typography>
        <RadioGroup value={config.privacyMode} onChange={(e) => void updateConfig({ privacyMode: e.target.value as "whole" | "private" })}>
          <FormControlLabel value="whole" control={<Radio size="small" />} label={<Typography sx={{ fontSize: 14 }}>整屏</Typography>} />
          <FormControlLabel value="private" control={<Radio size="small" />} label={<Typography sx={{ fontSize: 14 }}>仅指定应用</Typography>} />
        </RadioGroup>
        {config.privacyMode === "private" && (
          <Box sx={{ display: "flex", gap: 1, alignItems: "center", mt: 1.5, flexWrap: "wrap" }}>
            <TextField select label="应用" value={config.privateApp || ""} onChange={(e) => void updateConfig({ privateApp: e.target.value || null })} sx={{ width: 240 }}>
              <MenuItem value="">请选择</MenuItem>
              {targets.map((tg) => { const name = String((tg as unknown as { appName?: string; app_name?: string }).appName || (tg as unknown as { app_name?: string }).app_name || tg.title); return <MenuItem key={`${name}-${tg.pid}`} value={name}>{name}</MenuItem>; })}
              {config.privateApp && !targets.some((tg) => String((tg as unknown as { appName?: string; app_name?: string }).appName || (tg as unknown as { app_name?: string }).app_name) === config.privateApp) && <MenuItem value={config.privateApp}>{config.privateApp}</MenuItem>}
            </TextField>
            <Button startIcon={<RefreshRoundedIcon />} onClick={() => void refresh()}>刷新</Button>
          </Box>
        )}
      </Card>

      <Dialog open={driveDialog} onClose={() => setDriveDialog(false)} maxWidth="xs" fullWidth>
        <DialogTitle>允许接管？</DialogTitle>
        <DialogContent>
          <Typography sx={{ fontSize: 14, color: t.onSurfaceVariant, lineHeight: 1.65 }}>接管会直接使用你的鼠标和键盘。</Typography>
        </DialogContent>
        <DialogActions sx={{ px: 3, pb: 2.5 }}>
          <Button onClick={() => setDriveDialog(false)} sx={{ color: t.onSurfaceVariant }}>取消</Button>
          <Button variant="contained" onClick={() => { setDriveDialog(false); void updateConfig({ driveAllowed: true }); }}>允许</Button>
        </DialogActions>
      </Dialog>
    </Box>
  );
}
