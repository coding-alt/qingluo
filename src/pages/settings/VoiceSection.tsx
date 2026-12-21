import { useEffect, useState } from "react";
import { Alert, Box, Button, Card, MenuItem, Slider, TextField, ToggleButton, ToggleButtonGroup, Typography } from "@mui/material";
import VolumeUpRoundedIcon from "@mui/icons-material/VolumeUpRounded";
import { useTheme } from "@mui/material/styles";
import { api } from "../../api";
import { useApp } from "../../store";
import { Row, SectionTitle } from "./GeneralSection";
import type { SttConfig, TtsConfig, VoiceCatalog } from "../../types";

const DEFAULT_EDGE_VOICE = "zh-CN-XiaoxiaoNeural";

function langSuffix(lang: string): string {
  if (lang.includes("TW")) return "（台湾）";
  if (lang.includes("HK")) return "（粤语）";
  return "";
}

export function VoiceSection() {
  const theme = useTheme();
  const t = theme.tokens;
  const config = useApp((s) => s.config);
  const updateConfig = useApp((s) => s.updateConfig);
  const [previewText, setPreviewText] = useState("你好，我是小落。");
  const [ttsResult, setTtsResult] = useState<{ ok: boolean; text: string } | null>(null);
  const [catalog, setCatalog] = useState<VoiceCatalog>({ edge: [], system: [] });
  useEffect(() => {
    void api.voiceCatalog().then(setCatalog).catch(() => undefined);
  }, []);
  const systemVoices = catalog.system;
  const macVoice = config?.tts.macVoice || "";
  const macValid = !!macVoice && systemVoices.some((v) => v.id === macVoice);
  // Legacy cloud STT/TTS settings are no longer exposed; migrate them to the zero-config defaults.
  useEffect(() => {
    if (!config) return;
    const patch: Partial<import("../../types").AppConfig> = {};
    if (config.stt.engine !== "apple") patch.stt = { ...config.stt, engine: "apple" };
    if (config.tts.engine === "cloud") patch.tts = { ...config.tts, engine: "edge", enabled: true };
    if (Object.keys(patch).length) void updateConfig(patch);
  }, [config, updateConfig]);
  // Drop stale/invalid system voice ids once the system catalogue is available.
  useEffect(() => {
    if (config && config.tts.engine === "mac" && macVoice && systemVoices.length > 0 && !macValid) {
      void updateConfig({ tts: { ...config.tts, macVoice: "" } });
    }
  }, [config, systemVoices, macVoice, macValid, updateConfig]);
  if (!config) return null;
  const stt = config.stt;
  const tts = config.tts;
  const ttsEngine = (tts.engine === "cloud" ? "edge" : tts.engine) as TtsConfig["engine"];
  const setStt = (patch: Partial<SttConfig>) => void updateConfig({ stt: { ...stt, ...patch } });
  const setTts = (patch: Partial<TtsConfig>) => void updateConfig({ tts: { ...tts, ...patch } });
  const edgeVoice = tts.edgeVoice || DEFAULT_EDGE_VOICE;
  const edgeOptions = catalog.edge.length > 0 ? catalog.edge : [
    { id: DEFAULT_EDGE_VOICE, label: "晓晓", note: "" },
    { id: "zh-CN-YunxiNeural", label: "云希", note: "" },
  ];
  const edgeHasCurrent = edgeOptions.some((v) => v.id === edgeVoice);
  const macValue = macValid ? tts.macVoice : "__auto__";
  const preview = async () => {
    setTtsResult(null);
    try { await api.ttsPreview(previewText.trim()); setTtsResult({ ok: true, text: "正在播放" }); }
    catch (e) { setTtsResult({ ok: false, text: String(e) }); }
  };

  return (
    <Box>
      <SectionTitle title="语音" />
      <Card sx={{ p: 2.5, mb: 2, borderRadius: "12px" }}>
        <Typography sx={{ fontWeight: 600, fontSize: 14, mb: 1.5 }}>语音识别</Typography>
        <Box sx={{ display: "flex", gap: 1.5, flexWrap: "wrap" }}>
          <TextField select label="语言" value={stt.language} onChange={(e) => void setStt({ language: e.target.value })} sx={{ width: 180 }}>
            <MenuItem value="zh">中文</MenuItem>
            <MenuItem value="auto">自动</MenuItem>
            <MenuItem value="en">English</MenuItem>
          </TextField>
        </Box>
        <Row title="说话方式">
          <ToggleButtonGroup exclusive size="small" value={config.talkStyle} onChange={(_, v) => v && void updateConfig({ talkStyle: v })}>
            <ToggleButton value="hold" sx={{ px: 2 }}>按住说话</ToggleButton>
            <ToggleButton value="tap" sx={{ px: 2 }}>点按说话</ToggleButton>
          </ToggleButtonGroup>
        </Row>
      </Card>

      <Card sx={{ p: 2.5, borderRadius: "12px" }}>
        <Typography sx={{ fontWeight: 600, fontSize: 14, mb: 1.5 }}>语音播报</Typography>
        <ToggleButtonGroup exclusive size="small" value={ttsEngine} onChange={(_, v) => v && void setTts({ engine: v, enabled: v !== "off" })} sx={{ mb: 1.5, flexWrap: "wrap" }}>
          <ToggleButton value="edge" sx={{ px: 2 }}>Edge-TTS（默认）</ToggleButton>
          <ToggleButton value="mac" sx={{ px: 2 }}>系统语音</ToggleButton>
          <ToggleButton value="off" sx={{ px: 2 }}>关闭</ToggleButton>
        </ToggleButtonGroup>

        {ttsEngine === "edge" && (
          <TextField select label="音色" value={edgeVoice} onChange={(e) => void setTts({ edgeVoice: e.target.value })} sx={{ maxWidth: 420, width: "100%" }}>
            {edgeOptions.map((v) => <MenuItem key={v.id} value={v.id}>{v.label}{v.id === DEFAULT_EDGE_VOICE ? "（默认）" : ""}</MenuItem>)}
            {!edgeHasCurrent && <MenuItem value={edgeVoice}>{edgeVoice}</MenuItem>}
          </TextField>
        )}
        {ttsEngine === "mac" && (
          systemVoices.length > 0 ? (
            <TextField select label="音色" value={macValue} onChange={(e) => void setTts({ macVoice: e.target.value === "__auto__" ? "" : e.target.value })} sx={{ maxWidth: 420, width: "100%" }}>
              <MenuItem value="__auto__">自动（默认）</MenuItem>
              {systemVoices.map((v) => <MenuItem key={v.id} value={v.id}>{v.name}{langSuffix(v.lang)}</MenuItem>)}
            </TextField>
          ) : (
            <TextField label="音色" value={tts.macVoice} onChange={(e) => void setTts({ macVoice: e.target.value })} placeholder="自动（默认）" sx={{ maxWidth: 420, width: "100%" }} />
          )
        )}
        {ttsEngine === "off" && <Typography sx={{ fontSize: 13, color: t.onSurfaceVariant }}>已关闭播报</Typography>}

        {ttsEngine !== "off" && (
          <>
            <Box sx={{ display: "flex", alignItems: "center", gap: 2, mt: 2 }}>
              <Typography sx={{ fontSize: 13.5, fontWeight: 600 }}>语速</Typography>
              <Slider aria-label="语速" value={tts.speed} min={0.6} max={1.6} step={0.1} onChange={(_, v) => void setTts({ speed: v as number })} sx={{ width: 200 }} />
              <Typography className="ql-mono" sx={{ fontSize: 13 }}>{tts.speed.toFixed(1)}×</Typography>
            </Box>
            <Box sx={{ display: "flex", gap: 1, mt: 1.5, alignItems: "center", flexWrap: "wrap" }}>
              <TextField label="试听" value={previewText} onChange={(e) => setPreviewText(e.target.value)} sx={{ flex: 1, minWidth: 220 }} />
              <Button variant="contained" startIcon={<VolumeUpRoundedIcon />} disabled={!previewText.trim()} onClick={() => void preview()}>试听</Button>
            </Box>
            {ttsResult && <Alert severity={ttsResult.ok ? "success" : "error"} sx={{ mt: 1.5 }}>{ttsResult.text}</Alert>}
          </>
        )}
      </Card>
    </Box>
  );
}
