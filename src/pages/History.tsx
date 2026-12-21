import { useEffect, useMemo, useRef, useState } from "react";
import { Box, Button, Card, Chip, Dialog, DialogActions, DialogContent, DialogTitle, IconButton, InputAdornment, TextField, Typography } from "@mui/material";
import SearchRoundedIcon from "@mui/icons-material/SearchRounded";
import DeleteOutlineRoundedIcon from "@mui/icons-material/DeleteOutlineRounded";
import ReplayRoundedIcon from "@mui/icons-material/ReplayRounded";
import CloseRoundedIcon from "@mui/icons-material/CloseRounded";
import HistoryRoundedIcon from "@mui/icons-material/HistoryRounded";
import { useTheme } from "@mui/material/styles";
import { api } from "../api";
import { useApp } from "../store";
import { StepTimeline } from "../components/StepTimeline";
import { STATUS_LABEL, type Task } from "../types";
import { STATUS_TONE, dayLabel, fmtDuration, timeAgo } from "../lib/format";

export function History() {
  const theme = useTheme();
  const t = theme.tokens;
  const toast = useApp((s) => s.toast);
  const submitTask = useApp((s) => s.submitTask);
  const setPage = useApp((s) => s.setPage);
  const historyVersion = useApp((s) => s.historyVersion);
  const activeTask = useApp((s) => s.activeTask);
  const deleteTask = useApp((s) => s.deleteTask);
  const loadedOnce = useRef(false);
  const [query, setQuery] = useState("");
  const [tasks, setTasks] = useState<Task[]>([]);
  const [loading, setLoading] = useState(true);
  const [selected, setSelected] = useState<Task | null>(null);
  const [deleteOpen, setDeleteOpen] = useState(false);

  const load = async (q: string) => {
    setLoading(true);
    try {
      const list = await api.listTasks(q.trim() || undefined);
      setTasks(list);
      setSelected((cur) => (cur ? list.find((x) => x.id === cur.id) || cur : cur));
    } catch (e) {
      toast("error", String(e));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    if (!loadedOnce.current) return;
    void load(query);
    // eslint-disable-next-line
  }, [historyVersion]);
  useEffect(() => {
    if (!loadedOnce.current) { loadedOnce.current = true; void load(query); return; }
    const id = window.setTimeout(() => void load(query), 180);
    return () => window.clearTimeout(id);
    // eslint-disable-next-line
  }, [query]);

  const groups = useMemo(() => {
    const map = new Map<string, Task[]>();
    for (const task of tasks) {
      const key = dayLabel(task.createdAt);
      if (!map.has(key)) map.set(key, []);
      map.get(key)!.push(task);
    }
    return [...map.entries()];
  }, [tasks]);

  const removeTask = async () => {
    if (!selected) return;
    try {
      await deleteTask(selected.id);
      setDeleteOpen(false);
      setSelected(null);
      await load(query);
    } catch (e) { toast("error", String(e)); }
  };

  return (
    <Box sx={{ height: "100%", display: "flex", flexDirection: "column" }}>
      <Box sx={{ px: 4, pt: 3.5, pb: 2, flexShrink: 0 }}>
        <Typography component="h1" sx={{ fontSize: 20, fontWeight: 600, mb: 2 }}>历史</Typography>
        <TextField
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="搜索任务记录"
          sx={{ maxWidth: 380, width: "100%" }}
          InputProps={{ startAdornment: <InputAdornment position="start"><SearchRoundedIcon sx={{ color: t.outline, fontSize: 19 }} /></InputAdornment> }}
        />
      </Box>
      <Box sx={{ flex: 1, overflowY: "auto", px: 4, pb: 4 }}>
        {loading && tasks.length === 0 && <Typography sx={{ color: t.onSurfaceVariant, py: 4 }}>加载中…</Typography>}
        {!loading && tasks.length === 0 && (
          <Card sx={{ p: 4, textAlign: "center", borderRadius: "12px", bgcolor: t.surfaceContainerLow, borderStyle: "dashed" }}>
            <HistoryRoundedIcon sx={{ fontSize: 36, color: t.outline, mb: 1 }} />
            <Typography sx={{ fontWeight: 500, fontSize: 15, color: t.onSurface }}>{query.trim() ? "没有找到相关记录" : "还没有记录"}</Typography>
            {!query.trim() && <Button variant="contained" sx={{ mt: 2 }} onClick={() => setPage("home")}>回到首页</Button>}
          </Card>
        )}
        {groups.map(([day, list]) => (
          <Box key={day} sx={{ mb: 2.5 }}>
            <Typography sx={{ fontSize: 12, fontWeight: 500, color: t.onSurfaceVariant, mb: 1, px: 0.25 }}>{day}</Typography>
            <Box sx={{ display: "flex", flexDirection: "column", gap: 1 }}>
              {list.map((task) => (
                <Card key={task.id} onClick={() => setSelected(task)} sx={{ p: 1.5, borderRadius: "10px", cursor: "pointer", display: "flex", alignItems: "center", gap: 1.75, transition: "border-color 160ms, box-shadow 160ms", "&:hover": { borderColor: t.primary, boxShadow: theme.palette.mode === "dark" ? "0 2px 10px rgba(0,0,0,0.35)" : "0 2px 10px rgba(0,0,0,0.06)" } }}>
                  <Box sx={{ flex: 1, minWidth: 0 }}>
                    <Typography sx={{ fontWeight: 500, fontSize: 14, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{task.title}</Typography>
                    <Typography sx={{ fontSize: 12, color: t.onSurfaceVariant, mt: 0.25 }}>{timeAgo(task.createdAt)} · {fmtDuration(task.durationMs)}</Typography>
                  </Box>
                  <Chip size="small" label={STATUS_LABEL[task.status]} color={STATUS_TONE[task.status] === "default" ? undefined : STATUS_TONE[task.status]} sx={{ height: 22, fontSize: 11.5 }} />
                </Card>
              ))}
            </Box>
          </Box>
        ))}
      </Box>

      <Dialog open={!!selected && !deleteOpen} onClose={() => setSelected(null)} maxWidth="sm" fullWidth>
        {selected && (
          <>
            <DialogTitle sx={{ display: "flex", alignItems: "flex-start", gap: 1.5, pr: 2 }}>
              <Box sx={{ flex: 1, minWidth: 0 }}>
                <Typography sx={{ fontSize: 17, fontWeight: 600, lineHeight: 1.45 }}>{selected.title}</Typography>
                <Typography sx={{ fontSize: 12.5, color: t.onSurfaceVariant, mt: 0.5 }}>{timeAgo(selected.createdAt)} · {fmtDuration(selected.durationMs)}</Typography>
              </Box>
              <IconButton size="small" onClick={() => setSelected(null)} aria-label="关闭" sx={{ mt: -0.5, mr: -1 }}><CloseRoundedIcon sx={{ fontSize: 20 }} /></IconButton>
            </DialogTitle>
            <DialogContent dividers>
              {selected.prompt && selected.prompt !== selected.title && <Typography sx={{ fontSize: 13, color: t.onSurfaceVariant, mb: 1.5 }}>{selected.prompt}</Typography>}
              {selected.summary && <Box sx={{ p: 1.5, borderRadius: "8px", bgcolor: t.primaryContainer, border: `1px solid ${t.primary}26`, mb: 2 }}><Typography sx={{ fontSize: 13.5, lineHeight: 1.7, whiteSpace: "pre-wrap", wordBreak: "break-word" }}>{selected.summary}</Typography></Box>}
              <StepTimeline steps={selected.steps} max={10000} />
            </DialogContent>
            <DialogActions sx={{ px: 3, py: 2 }}>
              <Button color="error" startIcon={<DeleteOutlineRoundedIcon />} onClick={() => setDeleteOpen(true)}>删除</Button>
              <Box sx={{ flex: 1 }} />
              <Button
                variant="contained"
                startIcon={<ReplayRoundedIcon />}
                disabled={!selected.prompt.trim() || (!!activeTask && !["done", "failed", "stopped"].includes(activeTask.status))}
                onClick={() => { void submitTask(selected.prompt, "history"); setSelected(null); setPage("home"); }}
              >再运行一次</Button>
            </DialogActions>
          </>
        )}
      </Dialog>

      <Dialog open={deleteOpen} onClose={() => setDeleteOpen(false)} maxWidth="xs" fullWidth>
        <DialogTitle>删除这条记录？</DialogTitle>
        <DialogContent><Typography sx={{ color: t.onSurfaceVariant }}>删除后无法恢复。</Typography></DialogContent>
        <DialogActions sx={{ px: 3, pb: 2.5 }}>
          <Button onClick={() => setDeleteOpen(false)} sx={{ color: t.onSurfaceVariant }}>取消</Button>
          <Button variant="contained" color="error" onClick={() => void removeTask()}>删除</Button>
        </DialogActions>
      </Dialog>
    </Box>
  );
}
