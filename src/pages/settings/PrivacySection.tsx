import { useState } from "react";
import { Alert, Box, Button, Card, Dialog, DialogActions, DialogContent, DialogTitle, Typography } from "@mui/material";
import DeleteForeverRoundedIcon from "@mui/icons-material/DeleteForeverRounded";
import FileDownloadRoundedIcon from "@mui/icons-material/FileDownloadRounded";
import { useTheme } from "@mui/material/styles";
import { api, pickSavePath } from "../../api";
import { useApp } from "../../store";
import { SectionTitle } from "./GeneralSection";

export function PrivacySection() {
  const theme = useTheme();
  const t = theme.tokens;
  const refresh = useApp((s) => s.refresh);
  const refreshNotes = useApp((s) => s.refreshNotes);
  const refreshMemories = useApp((s) => s.refreshMemories);
  const toast = useApp((s) => s.toast);
  const [exported, setExported] = useState<string | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [busy, setBusy] = useState(false);

  const exportData = async () => {
    setBusy(true);
    try {
      const path = await pickSavePath("qingluo-export.zip");
      if (!path) return;
      await api.exportData(path);
      setExported(path);
      toast("info", "已导出");
    } catch (e) { toast("error", String(e)); } finally { setBusy(false); }
  };
  const wipe = async () => {
    setBusy(true);
    try {
      await api.deleteAllData();
      setDeleting(false);
      setExported(null);
      await refresh();
      await refreshNotes();
      await refreshMemories();
      toast("info", "已删除全部数据");
    } catch (e) { toast("error", String(e)); } finally { setBusy(false); }
  };

  return (
    <Box>
      <SectionTitle title="数据" desc="只保存在这台电脑上。" />
      <Card sx={{ p: 2.5 }}>
        <Box sx={{ display: "flex", gap: 1, flexWrap: "wrap" }}>
          <Button variant="outlined" startIcon={<FileDownloadRoundedIcon />} disabled={busy} onClick={() => void exportData()}>导出数据</Button>
          <Button variant="outlined" color="error" startIcon={<DeleteForeverRoundedIcon />} disabled={busy} onClick={() => setDeleting(true)}>删除全部数据</Button>
        </Box>
        {exported && <Alert severity="success" sx={{ mt: 1.5, borderRadius: "12px" }}>已导出到 {exported}</Alert>}
      </Card>

      <Dialog open={deleting} onClose={() => setDeleting(false)} maxWidth="xs" fullWidth>
        <DialogTitle>删除全部数据？</DialogTitle>
        <DialogContent>
          <Typography sx={{ fontSize: 14, color: t.onSurfaceVariant, lineHeight: 1.65 }}>记录、设置和已保存的密钥都会被永久删除，无法恢复。</Typography>
        </DialogContent>
        <DialogActions sx={{ px: 3, pb: 2.5 }}>
          <Button onClick={() => setDeleting(false)} sx={{ color: t.onSurfaceVariant }}>取消</Button>
          <Button variant="contained" color="error" disabled={busy} onClick={() => void wipe()}>{busy ? "正在删除…" : "删除"}</Button>
        </DialogActions>
      </Dialog>
    </Box>
  );
}
