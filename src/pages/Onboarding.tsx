import { useEffect, useState } from "react";
import { Alert, Box, Button, Card, Checkbox, Chip, FormControlLabel, LinearProgress, MenuItem, TextField, Typography } from "@mui/material";
import ArrowBackRoundedIcon from "@mui/icons-material/ArrowBackRounded";
import ArrowForwardRoundedIcon from "@mui/icons-material/ArrowForwardRounded";
import CheckCircleRoundedIcon from "@mui/icons-material/CheckCircleRounded";
import ErrorOutlineRoundedIcon from "@mui/icons-material/ErrorOutlineRounded";
import { useTheme } from "@mui/material/styles";
import { api, openExternal } from "../api";
import { useApp } from "../store";
import { Logo } from "../components/Logo";
import type { ModelInfo, Permissions, ProviderPresetView } from "../types";

const STEPS = ["欢迎", "系统权限", "连接模型", "数据使用"];

function PermissionRow({ ok, label, desc, kind }: { ok: boolean; label: string; desc: string; kind: "screen" | "accessibility" | "input-monitoring" | "microphone" }) {
  const theme = useTheme();
  const t = theme.tokens;
  const toast = useApp((s) => s.toast);
  const refreshPermissions = useApp((s) => s.refreshPermissions);
  const [busy, setBusy] = useState(false);
  const request = async () => {
    if (busy) return;
    setBusy(true);
    try {
      await api.openPermission(kind);
      await refreshPermissions();
    } catch { toast("error", "无法打开系统设置"); } finally { setBusy(false); }
  };
  return (
    <Box sx={{ display: "flex", alignItems: "center", gap: 1.5, p: 1.75, borderRadius: "10px", bgcolor: t.surfaceContainerLowest, border: `1px solid ${t.outlineVariant}` }}>
      <Box sx={{ width: 34, height: 34, borderRadius: "8px", bgcolor: ok ? t.successContainer : t.surfaceContainerHigh, color: ok ? t.success : t.outline, display: "flex", alignItems: "center", justifyContent: "center", flexShrink: 0 }}>
        {ok ? <CheckCircleRoundedIcon sx={{ fontSize: 19 }} /> : <ErrorOutlineRoundedIcon sx={{ fontSize: 19 }} />}
      </Box>
      <Box sx={{ flex: 1, minWidth: 0 }}>
        <Typography sx={{ fontWeight: 500, fontSize: 14 }}>{label}</Typography>
        <Typography sx={{ fontSize: 12.5, color: t.onSurfaceVariant, mt: 0.25 }}>{desc}</Typography>
      </Box>
      {ok ? <Chip size="small" label="已开启" color="success" sx={{ fontWeight: 500 }} /> : (
        <Button size="small" variant="contained" disabled={busy} onClick={() => void request()}>{busy ? "处理中…" : "开启"}</Button>
      )}
    </Box>
  );
}

export function Onboarding() {
  const theme = useTheme();
  const t = theme.tokens;
  const boot = useApp((s) => s.boot);
  const config = useApp((s) => s.config);
  const presets = useApp((s) => s.presets);
  const hasKeys = useApp((s) => s.hasKeys);
  const permissions = useApp((s) => s.permissions);
  const updateConfig = useApp((s) => s.updateConfig);
  const saveKey = useApp((s) => s.saveKey);
  const refresh = useApp((s) => s.refresh);
  const refreshPermissions = useApp((s) => s.refreshPermissions);
  const toast = useApp((s) => s.toast);
  const finishOnboarding = useApp((s) => s.finishOnboarding);
  const [step, setStep] = useState(0);
  const [providerId, setProviderId] = useState("bailian");
  const [baseUrl, setBaseUrl] = useState(presets.find((p) => p.id === "bailian")?.baseUrl || "");
  const [model, setModel] = useState("");
  const [models, setModels] = useState<ModelInfo[]>([]);
  const [modelsNote, setModelsNote] = useState<string | null>(null);
  const [keyInput, setKeyInput] = useState("");
  const [testMsg, setTestMsg] = useState<{ ok: boolean; text: string } | null>(null);
  const [testing, setTesting] = useState(false);
  const [agreed, setAgreed] = useState(false);
  const [checking, setChecking] = useState(false);
  const [finishing, setFinishing] = useState(false);
  const cnPresets = presets.filter((p) => p.region === "cn");

  const pickProvider = (p: ProviderPresetView) => {
    setProviderId(p.id); setBaseUrl(p.baseUrl); setModel(""); setModels([]); setModelsNote(null); setTestMsg(null); setKeyInput("");
  };
  const preset = presets.find((p) => p.id === providerId);
  const keySaved = !!hasKeys[providerId];
  const canFetch = !!preset && !!baseUrl.trim() && (!!keyInput.trim() || keySaved || !preset.needsKey);
  useEffect(() => {
    if (step !== 1) return;
    const onFocus = () => { void refreshPermissions(); };
    window.addEventListener("focus", onFocus);
    const id = window.setInterval(() => { void refreshPermissions(); }, 1500);
    return () => { window.removeEventListener("focus", onFocus); window.clearInterval(id); };
  }, [step, refreshPermissions]);
  useEffect(() => {
    if (!canFetch) return;
    let cancelled = false;
    const id = window.setTimeout(async () => {
      setModelsNote("正在获取模型…");
      try {
        const [list, warning] = await api.listModels(providerId, baseUrl, keyInput.trim() || null, "auto");
        if (cancelled) return;
        if (warning) { setModels([]); setModelsNote(warning); return; }
        setModels(list);
        if (list.length === 0) { setModelsNote("没有可用模型"); return; }
        setModelsNote(null);
        setModel((cur) => cur.trim() ? cur : (list.find((m) => m.vision) || list[0]).id);
      } catch (e) {
        if (!cancelled) { setModels([]); setModelsNote(String(e)); }
      }
    }, 450);
    return () => { cancelled = true; window.clearTimeout(id); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [providerId, baseUrl, keyInput, keySaved]);
  const testAndSave = async () => {
    setTesting(true); setTestMsg(null);
    try {
      if (keyInput.trim()) await saveKey(providerId, keyInput.trim());
      const msg = await api.testProvider(providerId, baseUrl, model, null, {}, "auto");
      const picked = models.find((m) => m.id === model);
      await updateConfig({ planner: { provider: providerId, baseUrl, model, keyAccount: "", extraHeaders: {}, visionOverride: picked ? picked.vision : null, protocol: "auto" } });
      setKeyInput("");
      setTestMsg({ ok: true, text: msg });
    } catch (e) { setTestMsg({ ok: false, text: String(e) }); } finally { setTesting(false); }
  };
  const recheck = async () => {
    setChecking(true);
    try { await refresh(); } catch { /* ignore */ } finally { setChecking(false); }
  };
  const finish = async () => {
    if (finishing) return;
    setFinishing(true);
    try {
      if (!config?.disclosureAcceptedAt) await api.acceptDisclosure();
      await finishOnboarding();
    } catch (e) { toast("error", String(e)); } finally { setFinishing(false); }
  };
  const perms = permissions as Permissions;
  const next = () => setStep((s) => Math.min(STEPS.length - 1, s + 1));
  const prev = () => setStep((s) => Math.max(0, s - 1));

  return (
    <Box sx={{ flex: 1, minHeight: 0, bgcolor: t.surface, display: "flex", flexDirection: "column" }}>
      <Box sx={{ height: 56, display: "flex", alignItems: "center", gap: 1.25, px: 3, bgcolor: t.surfaceContainerLow, borderBottom: `1px solid ${t.outlineVariant}` }}>
        <Logo size={24} />
        <Typography sx={{ fontWeight: 600, fontSize: 15 }}>轻落</Typography>
        <Box sx={{ flex: 1 }} />
        <Typography sx={{ fontSize: 12.5, color: t.onSurfaceVariant }}>{step + 1} / {STEPS.length} · {STEPS[step]}</Typography>
      </Box>
      <LinearProgress variant="determinate" value={((step + 1) / STEPS.length) * 100} sx={{ height: 3, borderRadius: 0, bgcolor: t.surfaceContainerHigh }} />
      <Box sx={{ flex: 1, overflowY: "auto", display: "flex", justifyContent: "center", px: 3, py: 4 }}>
        <Box sx={{ width: "100%", maxWidth: 620 }}>
          {step === 0 && (
            <Box className="ql-fade-up" sx={{ textAlign: "center", pt: 4 }}>
              <Box sx={{ display: "inline-flex", p: 2, borderRadius: "22px", background: t.gradient, mb: 3, boxShadow: `0 12px 32px ${t.primary}38` }}><Logo size={68} /></Box>
              <Typography component="h1" sx={{ fontSize: 26, fontWeight: 600, lineHeight: 1.4 }}>你好，我是轻落</Typography>
              <Typography sx={{ fontSize: 15, color: t.onSurfaceVariant, mt: 1.5, lineHeight: 1.8 }}>说一句话，小落替你在电脑上把事做完。</Typography>
            </Box>
          )}

          {step === 1 && (
            <Box className="ql-fade-up">
              <Typography component="h2" sx={{ fontSize: 18, fontWeight: 600, mb: 2 }}>开启系统权限</Typography>
              <Box sx={{ display: "flex", flexDirection: "column", gap: 1.25 }}>
                <PermissionRow ok={perms.screen} label="屏幕录制" desc="查看屏幕" kind="screen" />
                <PermissionRow ok={perms.accessibility} label="辅助功能" desc="操作应用" kind="accessibility" />
                <PermissionRow ok={perms.inputMonitoring} label="输入监控" desc="随时停止" kind="input-monitoring" />
                <PermissionRow ok={perms.microphone} label="麦克风" desc="语音输入" kind="microphone" />
              </Box>
              <Box sx={{ mt: 2 }}>
                <Button variant="outlined" disabled={checking} onClick={() => void recheck()}>{checking ? "检查中…" : "重新检查"}</Button>
              </Box>
            </Box>
          )}

          {step === 2 && (
            <Box className="ql-fade-up">
              <Typography component="h2" sx={{ fontSize: 18, fontWeight: 600, mb: 2 }}>连接模型</Typography>
              <Card sx={{ p: 2.5, borderRadius: "12px", display: "flex", flexDirection: "column", gap: 1.5 }}>
                <TextField select label="服务商" value={providerId} onChange={(e) => { const p = cnPresets.find((x) => x.id === e.target.value); if (p) pickProvider(p); }}>
                  {cnPresets.map((p) => <MenuItem key={p.id} value={p.id}>{p.name.split(" · ")[0]}</MenuItem>)}
                </TextField>
                <TextField type="password" autoComplete="off" label="API Key" value={keyInput} onChange={(e) => setKeyInput(e.target.value)} placeholder={keySaved ? "已保存，输入可替换" : "粘贴 API Key"} />
                {models.length > 0 ? (
                  <>
                    <TextField select label="模型" value={models.some((m) => m.id === model) ? model : (model.trim() ? "__current__" : "__custom__")} onChange={(e) => { const v = e.target.value; if (v === "__custom__") setModel(""); else if (v !== "__current__") setModel(v); }} helperText={modelsNote || undefined}>
                      {models.map((m) => <MenuItem key={m.id} value={m.id}>{m.id}{m.vision ? "" : "（纯文本）"}</MenuItem>)}
                      {!models.some((m) => m.id === model) && !!model.trim() && <MenuItem value="__current__">{model}（当前）</MenuItem>}
                      <MenuItem value="__custom__">手动填写…</MenuItem>
                    </TextField>
                    {!models.some((m) => m.id === model) && <TextField label="模型名称" value={model} onChange={(e) => setModel(e.target.value)} />}
                  </>
                ) : (
                  <TextField label="模型" value={model} onChange={(e) => setModel(e.target.value)} placeholder={canFetch ? "自动获取中…" : "填写 API Key 后自动获取"} helperText={modelsNote || undefined} />
                )}
                <Box sx={{ display: "flex", gap: 1, alignItems: "center", flexWrap: "wrap" }}>
                  <Button variant="contained" disabled={testing || !model.trim()} onClick={() => void testAndSave()}>{testing ? "测试中…" : "测试并保存"}</Button>
                  {preset?.keyUrl && <Button onClick={() => void openExternal(preset.keyUrl)}>获取 API Key</Button>}
                </Box>
                {testMsg && <Alert severity={testMsg.ok ? "success" : "error"}>{testMsg.text}</Alert>}
              </Card>
            </Box>
          )}

          {step === 3 && (
            <Box className="ql-fade-up">
              <Typography component="h2" sx={{ fontSize: 18, fontWeight: 600, mb: 2 }}>数据使用</Typography>
              <Card sx={{ p: 2.5, borderRadius: "12px", mb: 2 }}>
                <Typography sx={{ fontSize: 14, lineHeight: 1.9 }}>
                  任务内容、屏幕画面和语音会发送给你配置的服务。记录和密钥只保存在这台电脑上。
                </Typography>
              </Card>
              <FormControlLabel control={<Checkbox checked={!!config?.disclosureAcceptedAt || agreed} onChange={(e) => setAgreed(e.target.checked)} disabled={!!config?.disclosureAcceptedAt} />} label={<Typography sx={{ fontSize: 14 }}>我已了解并同意</Typography>} />
            </Box>
          )}
        </Box>
      </Box>
      <Box sx={{ px: 3, py: 1.75, bgcolor: t.surfaceContainerLow, borderTop: `1px solid ${t.outlineVariant}`, display: "flex", alignItems: "center", gap: 1 }}>
        <Button disabled={step === 0} startIcon={<ArrowBackRoundedIcon />} onClick={prev} sx={{ color: t.onSurfaceVariant }}>上一步</Button>
        <Box sx={{ flex: 1 }} />
        {step < STEPS.length - 1 ? (
          <Button variant="contained" endIcon={<ArrowForwardRoundedIcon />} onClick={next}>{step === 0 ? "开始" : "下一步"}</Button>
        ) : (
          <Button variant="contained" disabled={!(config?.disclosureAcceptedAt || agreed) || finishing} onClick={() => void finish()}>{finishing ? "正在完成…" : "开始使用"}</Button>
        )}
      </Box>
    </Box>
  );
}
