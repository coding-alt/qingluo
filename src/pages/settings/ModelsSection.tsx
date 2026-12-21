import { useEffect, useMemo, useRef, useState } from "react";
import { Alert, Box, Button, ButtonBase, Card, Chip, MenuItem, TextField, Typography } from "@mui/material";
import CheckCircleRoundedIcon from "@mui/icons-material/CheckCircleRounded";
import OpenInNewRoundedIcon from "@mui/icons-material/OpenInNewRounded";
import RefreshRoundedIcon from "@mui/icons-material/RefreshRounded";
import { useTheme } from "@mui/material/styles";
import { api, openExternal } from "../../api";
import { useApp } from "../../store";
import { SectionTitle } from "./GeneralSection";
import type { ModelInfo, ModelProtocol, ProviderConfig, ProviderPresetView } from "../../types";

const REGION_TABS: { key: "cn" | "custom" | "overseas"; label: string }[] = [
  { key: "cn", label: "国产" },
  { key: "custom", label: "自定义" },
  { key: "overseas", label: "海外" },
];

const PROTOCOLS: { value: ModelProtocol; label: string }[] = [
  { value: "auto", label: "自动识别" },
  { value: "openai_chat", label: "OpenAI Chat Completions" },
  { value: "openai_responses", label: "OpenAI Responses" },
  { value: "anthropic", label: "Anthropic Messages" },
];

function ProviderCard({ p, selected, hasKey, current, onClick }: { p: ProviderPresetView; selected: boolean; hasKey: boolean; current: boolean; onClick: () => void }) {
  const theme = useTheme();
  const t = theme.tokens;
  return (
    <Card
      onClick={onClick}
      role="button"
      tabIndex={0}
      onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); onClick(); } }}
      sx={{ p: 1.25, borderRadius: "8px", cursor: "pointer", display: "flex", alignItems: "center", gap: 1.25, borderColor: selected ? t.primary : t.outlineVariant, bgcolor: selected ? t.primaryContainer : t.surfaceContainerLow, transition: "border-color 160ms, background-color 160ms", "&:hover": { borderColor: t.primary } }}
    >
      <Box sx={{ width: 34, height: 34, borderRadius: "8px", bgcolor: p.color, color: "#fff", display: "flex", alignItems: "center", justifyContent: "center", fontWeight: 600, fontSize: p.short.length > 2 ? 10.5 : 14, flexShrink: 0 }}>{p.short.slice(0, 3)}</Box>
      <Box sx={{ flex: 1, minWidth: 0 }}>
        <Typography sx={{ fontWeight: 500, fontSize: 13.5, color: selected ? t.onPrimaryContainer : t.onSurface, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{p.name}</Typography>
        <Typography sx={{ fontSize: 11.5, color: t.onSurfaceVariant, display: "flex", alignItems: "center", gap: 0.5, mt: 0.25 }}>
          {p.needsKey ? (hasKey ? <><CheckCircleRoundedIcon sx={{ fontSize: 13, color: t.success }} /> 已保存</> : "未填写") : "无需 Key"}
          {current && <Chip size="small" label="使用中" sx={{ height: 18, fontSize: 10, ml: 0.5, bgcolor: selected ? t.primary : t.primaryContainer, color: selected ? t.onPrimary : t.primary, "& .MuiChip-label": { px: 0.75 } }} />}
        </Typography>
      </Box>
    </Card>
  );
}

function initialProvider(presets: ProviderPresetView[], provider: string | undefined): ProviderPresetView | undefined {
  const valid = provider && provider !== "demo" ? presets.find((p) => p.id === provider) : undefined;
  return valid || presets.find((p) => p.id === "bailian") || presets.find((p) => p.region === "cn");
}

export function ModelsSection() {
  const theme = useTheme();
  const t = theme.tokens;
  const config = useApp((s) => s.config);
  const presets = useApp((s) => s.presets);
  const hasKeys = useApp((s) => s.hasKeys);
  const updateConfig = useApp((s) => s.updateConfig);
  const saveKey = useApp((s) => s.saveKey);
  const deleteKey = useApp((s) => s.deleteKey);
  const startPreset = useMemo(() => initialProvider(presets, config?.planner.provider), [presets, config?.planner.provider]);
  const initialProfile = (): ProviderConfig => {
    if (config && config.planner.provider === startPreset?.id) return { ...config.planner, protocol: config.planner.protocol || "auto" };
    return { provider: startPreset?.id || "bailian", baseUrl: startPreset?.baseUrl || "", model: "", keyAccount: "", extraHeaders: {}, visionOverride: null, protocol: "auto" };
  };
  const [tab, setTab] = useState<"cn" | "custom" | "overseas">(() => {
    if (startPreset?.region === "overseas") return "overseas";
    if (startPreset?.region === "custom" || startPreset?.region === "local") return "custom";
    return "cn";
  });
  const [providerId, setProviderId] = useState(startPreset?.id || "bailian");
  const [draft, setDraft] = useState<ProviderConfig>(initialProfile);
  const [keyInput, setKeyInput] = useState("");
  const [models, setModels] = useState<ModelInfo[]>([]);
  const [modelsNote, setModelsNote] = useState<string | null>(null);
  const [busy, setBusy] = useState<"models" | "test" | "save" | null>(null);
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null);
  const reqSeq = useRef(0);

  const preset = useMemo(() => presets.find((p) => p.id === providerId), [presets, providerId]);
  const keySaved = !!hasKeys[providerId];
  const canFetch = !!preset && !!draft.baseUrl.trim() && (!!keyInput.trim() || keySaved || !preset.needsKey);

  const selectProvider = (p: ProviderPresetView) => {
    setProviderId(p.id);
    setResult(null); setModelsNote(null); setModels([]); setKeyInput("");
    const isCurrent = config?.planner.provider === p.id;
    setDraft(isCurrent
      ? { ...config!.planner, protocol: config!.planner.protocol || "auto" }
      : { provider: p.id, baseUrl: p.baseUrl, model: "", keyAccount: "", extraHeaders: {}, visionOverride: null, protocol: "auto" });
  };

  const fetchModels = async () => {
    if (!preset || !draft.baseUrl.trim()) return;
    const seq = ++reqSeq.current;
    setBusy("models");
    setModelsNote("正在获取模型…");
    try {
      const [list, warning] = await api.listModels(providerId, draft.baseUrl, keyInput.trim() || null, draft.protocol || "auto");
      if (seq !== reqSeq.current) return;
      if (warning) { setModels([]); setModelsNote(warning); return; }
      setModels(list);
      if (list.length === 0) { setModelsNote("没有可用模型"); return; }
      setModelsNote(null);
      setDraft((d) => {
        // Keep an existing model id (e.g. a Volcengine endpoint id `ep-…`) even when the
        // provider's /models list only returns foundation model names.
        if (d.model.trim()) return d;
        const pick = list.find((m) => m.vision) || list[0];
        return { ...d, model: pick.id, visionOverride: pick.vision };
      });
    } catch (e) {
      if (seq === reqSeq.current) { setModels([]); setModelsNote(String(e)); }
    } finally {
      if (seq === reqSeq.current) setBusy(null);
    }
  };

  // Auto-discover models once the endpoint and credential (typed or saved) are available.
  useEffect(() => {
    if (!canFetch) return;
    const id = window.setTimeout(() => { void fetchModels(); }, 450);
    return () => window.clearTimeout(id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [providerId, draft.baseUrl, draft.protocol, keyInput, keySaved]);

  const test = async () => {
    if (!draft.model.trim()) { setResult({ ok: false, text: "请填写模型" }); return; }
    setBusy("test"); setResult(null);
    try {
      const msg = await api.testProvider(providerId, draft.baseUrl, draft.model, keyInput.trim() || null, {}, draft.protocol || "auto");
      setResult({ ok: true, text: msg });
    } catch (e) { setResult({ ok: false, text: String(e) }); } finally { setBusy(null); }
  };

  const removeKey = async () => {
    await deleteKey(providerId);
    setModels([]);
    setResult({ ok: true, text: "已删除" });
  };

  const apply = async () => {
    if (!draft.baseUrl.trim() && providerId !== "custom") { setResult({ ok: false, text: "请填写接口地址" }); return; }
    if (!draft.model.trim()) { setResult({ ok: false, text: "请选择或填写模型" }); return; }
    setBusy("save");
    try {
      if (preset?.needsKey && keyInput.trim()) {
        await saveKey(providerId, keyInput.trim());
        setKeyInput("");
      }
      const picked = models.find((m) => m.id === draft.model);
      await updateConfig({ planner: { ...draft, provider: providerId, keyAccount: "", extraHeaders: draft.extraHeaders || {}, protocol: draft.protocol || "auto", visionOverride: picked ? picked.vision : (draft.visionOverride ?? null) } });
      setResult({ ok: true, text: "已保存" });
    } catch (e) { setResult({ ok: false, text: String(e) }); } finally { setBusy(null); }
  };

  if (!config || !preset) return null;
  const tabPresets = presets.filter((p) => (tab === "custom" ? (p.region === "custom" || p.region === "local") && p.id !== "demo" : p.region === tab));
  const selectedModel = models.find((m) => m.id === draft.model);
  const modelInList = models.some((m) => m.id === draft.model);
  const modelEmptyOrManual = draft.model === "" || !modelInList;

  return (
    <Box>
      <SectionTitle title="模型" />
      <Box sx={{ display: "flex", gap: 2.5, borderBottom: `1px solid ${t.outlineVariant}`, mb: 2 }}>
        {REGION_TABS.map((tb) => {
          const active = tab === tb.key;
          return (
            <ButtonBase key={tb.key} onClick={() => setTab(tb.key)} sx={{ position: "relative", pb: 1.25, fontSize: 14, fontWeight: active ? 600 : 400, color: active ? t.primary : t.onSurfaceVariant, transition: "color 160ms", "&:hover": { color: t.primary }, "&::after": active ? { content: '""', position: "absolute", left: 0, right: 0, bottom: -1, height: 2, borderRadius: "2px 2px 0 0", bgcolor: t.primary } : undefined }}>
              {tb.label}
            </ButtonBase>
          );
        })}
      </Box>

      {tab === "overseas" && <Alert severity="warning" sx={{ mb: 1.5 }}>海外服务可能无法直连，数据会传输到境外。</Alert>}

      <Box sx={{ display: "grid", gridTemplateColumns: { xs: "1fr 1fr", lg: "1fr 1fr 1fr" }, gap: 1.25, mb: 2.5 }}>
        {tabPresets.map((p) => <ProviderCard key={p.id} p={p} selected={providerId === p.id} hasKey={!!hasKeys[p.id]} current={config.planner.provider === p.id} onClick={() => selectProvider(p)} />)}
      </Box>

      <Card sx={{ p: 2.5, borderRadius: "12px" }}>
        <Box sx={{ display: "flex", alignItems: "center", gap: 1.25, mb: 2 }}>
          <Typography sx={{ flex: 1, fontWeight: 600, fontSize: 15 }}>{preset.name}</Typography>
          {preset.keyUrl && <Button size="small" endIcon={<OpenInNewRoundedIcon sx={{ fontSize: 14 }} />} onClick={() => void openExternal(preset.keyUrl)}>获取 Key</Button>}
        </Box>
        <Box sx={{ display: "flex", flexDirection: "column", gap: 1.5 }}>
          {providerId !== "ollama" && (
            <TextField label="接口地址" value={draft.baseUrl} onChange={(e) => setDraft({ ...draft, baseUrl: e.target.value })} />
          )}
          <TextField select label="接口协议" value={draft.protocol || "auto"} onChange={(e) => { setDraft({ ...draft, protocol: e.target.value as ModelProtocol, visionOverride: null }); setModels([]); setModelsNote(null); }}>
            {PROTOCOLS.map((p) => <MenuItem key={p.value} value={p.value}>{p.label}</MenuItem>)}
          </TextField>
          {preset.needsKey && (
            <Box sx={{ display: "flex", gap: 1, alignItems: "center", flexWrap: "wrap" }}>
              <TextField type="password" autoComplete="off" label="API Key" value={keyInput} onChange={(e) => setKeyInput(e.target.value)} placeholder={keySaved ? "已保存，输入可替换" : "粘贴 API Key"} sx={{ flex: 1, minWidth: 240 }} />
              {keySaved && <Button color="error" disabled={busy === "save"} onClick={() => void removeKey()}>删除</Button>}
            </Box>
          )}
          <Box sx={{ display: "flex", gap: 1, alignItems: "flex-start", flexWrap: "wrap" }}>
            {models.length > 0 ? (
              <TextField select label="模型" value={modelInList ? draft.model : (draft.model.trim() ? "__current__" : "__custom__")} onChange={(e) => { const v = e.target.value; if (v === "__custom__") setDraft({ ...draft, model: "", visionOverride: null }); else if (v !== "__current__") setDraft({ ...draft, model: v, visionOverride: models.find((m) => m.id === v)?.vision ?? null }); }} sx={{ flex: 1, minWidth: 240 }} helperText={modelsNote || undefined}>
                {models.map((m) => <MenuItem key={m.id} value={m.id}>{m.id}{m.vision ? "" : "（纯文本）"}</MenuItem>)}
                {!modelInList && !!draft.model.trim() && <MenuItem value="__current__">{draft.model}（当前）</MenuItem>}
                <MenuItem value="__custom__">手动填写…</MenuItem>
              </TextField>
            ) : (
              <TextField label="模型" value={draft.model} onChange={(e) => setDraft({ ...draft, model: e.target.value, visionOverride: null })} placeholder={canFetch ? "自动获取中…" : "填写 API Key 后自动获取"} sx={{ flex: 1, minWidth: 240 }} helperText={modelsNote || undefined} />
            )}
            <Button variant="outlined" startIcon={<RefreshRoundedIcon />} disabled={!canFetch || busy === "models"} onClick={() => void fetchModels()} sx={{ mt: 0.25 }}>{busy === "models" ? "获取中…" : "刷新"}</Button>
          </Box>
          {modelEmptyOrManual && models.length > 0 && <TextField label="模型名称" value={draft.model} onChange={(e) => setDraft({ ...draft, model: e.target.value, visionOverride: null })} />}
          {selectedModel && !selectedModel.vision && <Typography sx={{ fontSize: 12.5, color: t.onSurfaceVariant }}>纯文本模型：只能读取界面文字，准确度较低。</Typography>}
          <Box sx={{ display: "flex", gap: 1 }}>
            <Button variant="outlined" disabled={busy === "test"} onClick={() => void test()}>{busy === "test" ? "测试中…" : "测试"}</Button>
            <Button variant="contained" disabled={busy === "save"} onClick={() => void apply()}>{busy === "save" ? "保存中…" : "保存"}</Button>
          </Box>
        </Box>
        {result && <Alert severity={result.ok ? "success" : "error"} sx={{ mt: 1.5 }}>{result.text}</Alert>}
      </Card>
    </Box>
  );
}
