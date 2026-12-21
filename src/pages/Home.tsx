import { useEffect, useMemo, useRef, useState } from "react";
import { Alert, Box, Button, Card, Chip, InputBase, Typography } from "@mui/material";
import SendRoundedIcon from "@mui/icons-material/SendRounded";
import StopRoundedIcon from "@mui/icons-material/StopRounded";
import ArrowForwardRoundedIcon from "@mui/icons-material/ArrowForwardRounded";
import { useTheme } from "@mui/material/styles";
import { useApp } from "../store";
import { api } from "../api";
import { MicButton } from "../components/MicButton";
import { ModeSegmented } from "../components/ModeSegmented";
import { StepTimeline } from "../components/StepTimeline";
import { ConfirmCard } from "../components/ConfirmCard";
import { AnswerCard } from "../components/AnswerCard";
import { STATUS_LABEL, MODE_LABEL, type Task } from "../types";
import { STATUS_TONE } from "../lib/format";
import { fmtDuration, timeAgo } from "../lib/format";

const QUICK = ["往下滚一屏", "打开微信", "打开 B 站", "总结当前屏幕"];

function greeting(): string {
  const h = new Date().getHours();
  if (h < 6) return "夜深了";
  if (h < 12) return "上午好";
  if (h < 14) return "中午好";
  if (h < 18) return "下午好";
  return "晚上好";
}

function ActiveTaskCard({ task }: { task: Task }) {
  const theme = useTheme();
  const t = theme.tokens;
  const pendingConfirm = useApp((s) => s.pendingConfirm);
  const confirm = useApp((s) => s.confirm);
  const stopTask = useApp((s) => s.stopTask);
  const lastAnswer = useApp((s) => s.lastAnswer);
  const planDelta = useApp((s) => s.planDelta);
  const config = useApp((s) => s.config);
  const [now, setNow] = useState(Date.now());
  const running = !["done", "failed", "stopped"].includes(task.status);
  useEffect(() => {
    if (!running) return;
    const id = window.setInterval(() => setNow(Date.now()), 250);
    return () => window.clearInterval(id);
  }, [running]);
  const elapsed = running ? Math.max(0, now - task.createdAt) : (task.durationMs ?? (task.finishedAt ? task.finishedAt - task.createdAt : null));
  const answer = task.summary || (lastAnswer && lastAnswer.taskId === task.id ? lastAnswer.text : null);
  const showAnswerCard = !!answer;
  const liveTail = planDelta.trim().split("\n").filter(Boolean).slice(-1)[0] || "";
  return (
    <Card className="ql-fade-up" sx={{ p: 2.5, borderRadius: "16px", mb: 3 }}>
      <Box sx={{ display: "flex", alignItems: "flex-start", gap: 1.5 }}>
        <Box sx={{ flex: 1, minWidth: 0 }}>
          <Box sx={{ display: "flex", alignItems: "center", gap: 1, flexWrap: "wrap" }}>
            <Chip size="small" label={STATUS_LABEL[task.status]} color={STATUS_TONE[task.status] === "default" ? undefined : STATUS_TONE[task.status]} sx={{ height: 24, fontWeight: 700 }} />
            {task.mode !== "background" && <Chip size="small" variant="outlined" label={MODE_LABEL[task.mode]} sx={{ height: 24 }} />}
            {task.targetApp && <Chip size="small" label={task.targetApp} sx={{ height: 24, bgcolor: t.surfaceContainerHigh }} />}
          </Box>
          <Typography sx={{ fontSize: 17, fontWeight: 700, mt: 1, lineHeight: 1.45, wordBreak: "break-word" }}>{task.title || task.prompt || "正在处理…"}</Typography>
          {task.prompt && task.prompt !== task.title && <Typography sx={{ fontSize: 13, color: t.onSurfaceVariant, mt: 0.25, wordBreak: "break-word" }}>{task.prompt}</Typography>}
        </Box>
        <Box sx={{ textAlign: "right", flexShrink: 0 }}>
          <Typography className="ql-mono" sx={{ fontSize: 13, color: t.onSurfaceVariant }}>{elapsed != null ? fmtDuration(elapsed) : "—"}</Typography>
          {running && (
            <Button size="small" color="error" variant="outlined" startIcon={<StopRoundedIcon sx={{ fontSize: 16 }} />} onClick={() => void stopTask()} sx={{ mt: 1 }}>停止</Button>
          )}
        </Box>
      </Box>
      {running && (
        <Box sx={{ mt: 2, height: 3, borderRadius: "8px", overflow: "hidden", background: `linear-gradient(90deg, ${t.surfaceContainerHigh} 0%, ${t.primary} 50%, ${t.surfaceContainerHigh} 100%)`, backgroundSize: "200% 100%", animation: "ql-shimmer 1.6s linear infinite" }} />
      )}
      <Box sx={{ mt: 2 }}>
        {task.steps.length === 0 && running && (
          <Typography sx={{ fontSize: 13.5, color: t.onSurfaceVariant, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
            {liveTail ? `正在处理：${liveTail.slice(-80)}` : "正在处理…"}
          </Typography>
        )}
        <StepTimeline steps={task.steps} />
      </Box>
      {pendingConfirm && pendingConfirm.taskId === task.id && (
        <Box sx={{ mt: 2 }}>
          <ConfirmCard request={pendingConfirm} totalS={config?.confirmTimeoutS || 30} onResolve={(id, ok, reason) => void confirm(id, ok, reason)} />
        </Box>
      )}
      {showAnswerCard && answer && <AnswerCard task={task} text={answer} />}
    </Card>
  );
}

export function Home() {
  const theme = useTheme();
  const t = theme.tokens;
  const [text, setText] = useState("");
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const activeTask = useApp((s) => s.activeTask);
  const tasks = useApp((s) => s.tasks);
  const submitTask = useApp((s) => s.submitTask);
  const planner = useApp((s) => s.planner);
  const permissions = useApp((s) => s.permissions);
  const refresh = useApp((s) => s.refresh);
  const refreshPermissions = useApp((s) => s.refreshPermissions);
  const setPage = useApp((s) => s.setPage);
  const setSettingsSection = useApp((s) => s.setSettingsSection);
  const recent = useMemo(() => tasks.slice(0, 4), [tasks]);
  const busy = !!activeTask && !["done", "failed", "stopped"].includes(activeTask.status);
  const missing: string[] = [];
  if (!permissions.screen) missing.push("屏幕录制");
  if (!permissions.accessibility) missing.push("辅助功能");
  useEffect(() => {
    if (missing.length === 0) return;
    const onFocus = () => { void refreshPermissions(); };
    window.addEventListener("focus", onFocus);
    const id = window.setInterval(() => { void refreshPermissions(); }, 2000);
    return () => { window.removeEventListener("focus", onFocus); window.clearInterval(id); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [missing.length, refreshPermissions]);
  const send = () => {
    const v = text.trim();
    if (!v || busy) return;
    setText("");
    void submitTask(v, "text");
  };
  return (
    <Box sx={{ height: "100%", overflowY: "auto", px: 4, py: 3.5 }}>
      <Box sx={{ maxWidth: 880, mx: "auto" }}>
        <Typography variant="h1" sx={{ fontSize: 28, mb: 2.5 }}>{greeting()}，想让小落做什么？</Typography>

        {missing.length > 0 && (
          <Alert
            severity="warning"
            sx={{ mb: 2, borderRadius: "12px", alignItems: "center", "& .MuiAlert-message": { flex: 1 } }}
            action={
              <Box sx={{ display: "flex", gap: 1, flexWrap: "wrap" }}>
                {!permissions.accessibility && <Button size="small" variant="contained" color="warning" onClick={() => void api.openPermission("accessibility").then(() => refreshPermissions()).catch(() => {})}>开启辅助功能</Button>}
                {!permissions.screen && <Button size="small" variant="contained" color="warning" onClick={() => void api.openPermission("screen").then(() => refreshPermissions()).catch(() => {})}>开启屏幕录制</Button>}
                <Button size="small" onClick={() => void refresh()}>重新检查</Button>
              </Box>
            }
          >
            需要开启：{missing.join("、")}
          </Alert>
        )}
        <Card sx={{ p: 2, borderRadius: "16px", mb: 2 }}>
          <InputBase
            inputRef={inputRef}
            multiline
            minRows={2}
            maxRows={6}
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey && !(e.nativeEvent as KeyboardEvent).isComposing) { e.preventDefault(); send(); }
            }}
            placeholder="说说你想让我做什么…"
            inputProps={{ "aria-label": "任务描述", style: { fontSize: 16, lineHeight: 1.6 } }}
            sx={{ width: "100%", px: 0.5, py: 0.5, fontSize: 16 }}
          />
          <Box sx={{ display: "flex", alignItems: "center", gap: 1.25, mt: 1 }}>
            <MicButton />
            <Box sx={{ flex: 1 }} />
            <Button variant="contained" endIcon={<SendRoundedIcon sx={{ fontSize: 18 }} />} disabled={!text.trim() || busy} onClick={send} sx={{ px: 2.5, height: 44 }}>发送</Button>
          </Box>
        </Card>

        <Box sx={{ mb: 2.5 }}>
          <ModeSegmented />
        </Box>

        <Box sx={{ display: "flex", gap: 1, flexWrap: "wrap", mb: 3 }}>
          {QUICK.map((q) => (
            <Chip key={q} label={q} onClick={() => { if (!busy) void submitTask(q, "text"); }} clickable sx={{ height: 34, borderRadius: "8px", bgcolor: t.surfaceContainerHigh, "&:hover": { bgcolor: t.surfaceContainerHighest } }} />
          ))}
        </Box>

        {activeTask && <ActiveTaskCard task={activeTask} />}

        {!activeTask && planner.isDemo && (
          <Card sx={{ p: 2, mb: 3, borderRadius: "16px", display: "flex", alignItems: "center", gap: 1.5, bgcolor: t.surfaceContainer }}>
            <Typography sx={{ flex: 1, fontSize: 14, fontWeight: 600 }}>尚未配置模型</Typography>
            <Button size="small" variant="contained" onClick={() => setSettingsSection("models")}>去设置</Button>
          </Card>
        )}

        <Box sx={{ display: "flex", alignItems: "center", mb: 1.5 }}>
          <Typography variant="h3">最近</Typography>
          <Box sx={{ flex: 1 }} />
          <Button size="small" endIcon={<ArrowForwardRoundedIcon sx={{ fontSize: 16 }} />} onClick={() => setPage("history")} sx={{ color: t.primary }}>全部</Button>
        </Box>
        {recent.length === 0 ? (
          <Typography sx={{ color: t.onSurfaceVariant, py: 2 }}>还没有记录</Typography>
        ) : (
          <Box sx={{ display: "grid", gridTemplateColumns: { xs: "1fr", md: "1fr 1fr" }, gap: 1.5, pb: 4 }}>
            {recent.map((task) => (
              <Card key={task.id} onClick={() => setPage("history")} sx={{ p: 1.75, borderRadius: "16px", cursor: "pointer", display: "flex", alignItems: "center", gap: 1.5, "&:hover": { borderColor: t.primary } }}>
                <Box sx={{ flex: 1, minWidth: 0 }}>
                  <Typography sx={{ fontWeight: 650, fontSize: 14, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{task.title}</Typography>
                  <Typography sx={{ fontSize: 12, color: t.onSurfaceVariant }}>{timeAgo(task.createdAt)} · {fmtDuration(task.durationMs)}</Typography>
                </Box>
                <Chip size="small" label={STATUS_LABEL[task.status]} sx={{ height: 22, fontSize: 11.5 }} />
              </Card>
            ))}
          </Box>
        )}
      </Box>
    </Box>
  );
}
