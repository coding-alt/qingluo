use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::types::Mode;

pub const APP_ID: &str = "com.qingluo.desktop";
pub const KEYRING_SERVICE: &str = "com.qingluo.desktop";
pub const KEY_ACCOUNT_PREFIX: &str = "com.qingluo.desktop";
pub const DEFAULT_SHORTCUT: &str = "Alt+Space";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemePref { #[default] System, Light, Dark }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SeedColor { #[default] Blue, Green, Purple, Orange }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TalkStyle { #[default] Hold, Tap }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PointerTolerance { #[default] Normal, Assistive }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyMode { #[default] Whole, Private }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DeciderMode {
    #[default]
    Local,
    Llm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SttEngine {
    #[default]
    #[serde(alias = "local", alias = "server")]
    Apple,
    Cloud,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TtsEngine {
    #[default]
    Edge,
    #[serde(alias = "system")]
    Mac,
    Cloud,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ApiProtocol {
    /// Detect from the endpoint URL; default to OpenAI Chat Completions.
    #[default]
    Auto,
    OpenaiChat,
    OpenaiResponses,
    Anthropic,
}

impl ApiProtocol {
    pub fn from_name(name: Option<&str>) -> Self {
        match name.unwrap_or("auto").trim().to_ascii_lowercase().as_str() {
            "openai_chat" | "open_ai_chat" | "openai-chat" | "chat" => ApiProtocol::OpenaiChat,
            "openai_responses" | "open_ai_responses" | "openai-responses" | "responses" => ApiProtocol::OpenaiResponses,
            "anthropic" | "anthropic_messages" => ApiProtocol::Anthropic,
            _ => ApiProtocol::Auto,
        }
    }

    pub fn effective(self, base_url: &str) -> Self {
        match self {
            ApiProtocol::Auto => {
                let u = base_url.to_ascii_lowercase();
                if u.contains("anthropic.com") || u.contains("claude.ai") { ApiProtocol::Anthropic } else { ApiProtocol::OpenaiChat }
            }
            other => other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct ProviderConfig {
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub key_account: String,
    pub extra_headers: BTreeMap<String, String>,
    pub vision_override: Option<bool>,
    pub protocol: ApiProtocol,
}

impl ProviderConfig {
    pub fn key_account(&self) -> String {
        if self.key_account.is_empty() { self.provider.clone() } else { self.key_account.clone() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct DeciderConfig {
    pub mode: DeciderMode,
    pub provider: ProviderConfig,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SttConfig {
    pub engine: SttEngine,
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub key_account: String,
    pub language: String,
    pub hotwords: Vec<String>,
}

impl Default for SttConfig {
    fn default() -> Self {
        Self {
            engine: SttEngine::Apple,
            provider: "siliconflow".into(),
            base_url: "https://api.siliconflow.cn/v1".into(),
            model: "FunAudioLLM/SenseVoiceSmall".into(),
            key_account: String::new(),
            language: "zh".into(),
            hotwords: vec!["微信".into(), "钉钉".into(), "飞书".into(), "WPS".into(), "B站".into(), "小红书".into(), "支付宝".into(), "轻落".into(), "小落".into()],
        }
    }
}

impl SttConfig {
    pub fn key_account(&self) -> String {
        if self.key_account.is_empty() { self.provider.clone() } else { self.key_account.clone() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TtsConfig {
    pub engine: TtsEngine,
    pub enabled: bool,
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub key_account: String,
    /// 云端 API 音色（旧配置的 voice 字段继续作为云端音色）。
    pub voice: String,
    /// Edge-TTS 音色。
    pub edge_voice: String,
    /// macOS `say` 音色，留空自动使用中文音色。
    pub mac_voice: String,
    pub speed: f32,
}

impl Default for TtsConfig {
    fn default() -> Self {
        Self {
            engine: TtsEngine::Edge,
            enabled: true,
            provider: "siliconflow".into(),
            base_url: "https://api.siliconflow.cn/v1".into(),
            model: "FunAudioLLM/CosyVoice2-0.5B".into(),
            key_account: String::new(),
            voice: "FunAudioLLM/CosyVoice2-0.5B:alex".into(),
            edge_voice: "zh-CN-XiaoxiaoNeural".into(),
            mac_voice: String::new(),
            speed: 1.0,
        }
    }
}

impl TtsConfig {
    pub fn key_account(&self) -> String {
        if self.key_account.is_empty() { self.provider.clone() } else { self.key_account.clone() }
    }

    pub fn normalize(&mut self) {
        self.enabled = self.engine != TtsEngine::Off;
        if self.edge_voice.trim().is_empty() {
            self.edge_voice = "zh-CN-XiaoxiaoNeural".into();
        }
        if self.engine == TtsEngine::Mac && self.mac_voice.trim().is_empty() {
            let v = self.voice.trim();
            if !v.is_empty() && !v.contains(':') {
                self.mac_voice = v.to_string();
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LiveConfig {
    pub silence_ms: u32,
}

impl Default for LiveConfig {
    fn default() -> Self {
        Self { silence_ms: 1400 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AppConfig {
    pub theme: ThemePref,
    pub seed: SeedColor,
    pub autostart: bool,
    pub shortcut: String,
    pub talk_style: TalkStyle,
    pub mode: Mode,
    pub confirmations: bool,
    pub confirm_timeout_s: u64,
    pub drive_allowed: bool,
    pub pointer_tolerance: PointerTolerance,
    pub privacy_mode: PrivacyMode,
    pub private_app: Option<String>,
    pub show_companion: bool,
    pub draw_visible: bool,
    pub planner: ProviderConfig,
    pub decider: DeciderConfig,
    pub stt: SttConfig,
    pub tts: TtsConfig,
    pub live: LiveConfig,
    pub grounder: Option<ProviderConfig>,
    pub app_notes_enabled: bool,
    pub memory_enabled: bool,
    pub update_url: String,
    pub onboarding_done: bool,
    pub disclosure_accepted_at: Option<i64>,
    pub max_turns: u32,
    pub max_seconds: u64,
    pub capture_max_edge: u32,
    pub heartbeat_s: f64,
    pub first_run: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: ThemePref::System,
            seed: SeedColor::Blue,
            autostart: false,
            shortcut: DEFAULT_SHORTCUT.into(),
            talk_style: TalkStyle::Hold,
            mode: Mode::Background,
            confirmations: true,
            confirm_timeout_s: 30,
            drive_allowed: false,
            pointer_tolerance: PointerTolerance::Normal,
            privacy_mode: PrivacyMode::Whole,
            private_app: None,
            show_companion: true,
            draw_visible: true,
            planner: ProviderConfig {
                provider: "bailian".into(),
                base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1".into(),
                model: "qwen3-vl-plus".into(),
                ..Default::default()
            },
            decider: DeciderConfig::default(),
            stt: SttConfig::default(),
            tts: TtsConfig::default(),
            live: LiveConfig::default(),
            grounder: None,
            app_notes_enabled: true,
            memory_enabled: true,
            update_url: String::new(),
            onboarding_done: false,
            disclosure_accepted_at: None,
            max_turns: 12,
            max_seconds: 240,
            capture_max_edge: 1280,
            heartbeat_s: 2.0,
            first_run: true,
        }
    }
}

impl AppConfig {
    pub fn normalize(&mut self) {
        // Custom cloud STT/TTS configuration was removed from the UI; keep existing installs
        // on the zero-config defaults instead of silently using settings the user cannot see.
        if self.stt.engine == SttEngine::Cloud {
            self.stt.engine = SttEngine::Apple;
        }
        if self.tts.engine == TtsEngine::Cloud {
            self.tts.engine = TtsEngine::Edge;
            self.tts.enabled = true;
        }
        // Old versions stored a very short endpoint (e.g. 400 ms) that cut sentences in half.
        if self.live.silence_ms < 900 {
            self.live.silence_ms = 1400;
        }
        self.tts.normalize();
    }

    /// Keys live only in the OS keychain; the persisted config never contains them.
    pub fn redacted(&self) -> AppConfig { self.clone() }

    pub fn data_dir() -> PathBuf {
        dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join(APP_ID)
    }

    pub fn config_path() -> PathBuf { Self::data_dir().join("config.json") }

    pub fn load_or_default(path: &Path) -> AppConfig {
        match std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str::<AppConfig>(&s).ok()) {
            Some(mut c) => {
                // 旧版本默认 120 秒对视觉模型来说太短，升级到 240 秒。
                if c.max_seconds == 120 { c.max_seconds = 240; }
                c.normalize();
                c
            }
            None => AppConfig::default(),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() { std::fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }

    pub fn validate(&self) -> Result<(), String> {
        validate_shortcut(&self.shortcut)?;
        if self.confirm_timeout_s < 5 || self.confirm_timeout_s > 300 {
            return Err("确认倒计时需要在 5 到 300 秒之间".into());
        }
        if let Some(app) = &self.private_app { if app.trim().is_empty() { return Err("私有模式需要选择目标应用".into()); } }
        Ok(())
    }
}

/// Shortcuts that clash with system or Chinese input-method switching are refused.
pub fn validate_shortcut(accel: &str) -> Result<(), String> {
    let a = accel.trim();
    if a.is_empty() { return Err("快捷键不能为空".into()); }
    let lower = a.to_ascii_lowercase();
    let norm = lower.split('+').map(|p| p.trim()).filter(|p| !p.is_empty()).collect::<Vec<_>>().join("+");
    let parts: Vec<&str> = norm.split('+').collect();
    if parts.len() < 2 || parts.iter().all(|p| matches!(*p, "ctrl" | "control" | "alt" | "shift" | "cmd" | "meta" | "super")) {
        return Err("快捷键需要至少一个修饰键加一个普通按键，例如 Alt+Space".into());
    }
    let reserved = ["ctrl+space", "control+space", "cmd+space", "meta+space", "super+space", "win+space", "cmd+tab", "alt+tab", "cmd+`", "alt+f4", "ctrl+alt+delete", "cmd+q", "alt+f4,", "cmd+shift+3", "cmd+shift+4", "cmd+shift+5"];
    if reserved.contains(&norm.as_str()) {
        return Err(format!("「{accel}」通常被系统或输入法切换占用，请换一个组合"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_china_localized_decisions() {
        let c = AppConfig::default();
        assert_eq!(c.shortcut, "Alt+Space");
        assert_eq!(c.mode, Mode::Background);
        assert_eq!(c.confirm_timeout_s, 30);
        assert!(c.confirmations);
        assert!(!c.drive_allowed);
        assert!(c.tts.enabled);
        assert_eq!(c.tts.engine, TtsEngine::Edge);
        assert_eq!(c.tts.edge_voice, "zh-CN-XiaoxiaoNeural");
        assert_eq!(c.stt.language, "zh");
        assert_eq!(c.stt.engine, SttEngine::Apple);
        assert_eq!(c.planner.provider, "bailian");
        assert!(c.validate().is_ok());
    }

    #[test]
    fn legacy_tts_system_migrates_to_mac_without_cloud_voice() {
        let mut cfg: TtsConfig = serde_json::from_str(r#"{"engine":"system","enabled":false,"voice":"FunAudioLLM/CosyVoice2-0.5B:alex"}"#).unwrap();
        cfg.normalize();
        assert_eq!(cfg.engine, TtsEngine::Mac);
        assert!(cfg.enabled);
        assert_eq!(cfg.mac_voice, "");
        assert_eq!(cfg.voice, "FunAudioLLM/CosyVoice2-0.5B:alex");
        assert_eq!(cfg.edge_voice, "zh-CN-XiaoxiaoNeural");
    }

    #[test]
    fn legacy_system_custom_voice_moves_to_mac() {
        let mut cfg: TtsConfig = serde_json::from_str(r#"{"engine":"system","voice":"Tingting"}"#).unwrap();
        cfg.normalize();
        assert_eq!(cfg.engine, TtsEngine::Mac);
        assert_eq!(cfg.mac_voice, "Tingting");
    }

    #[test]
    fn tts_off_stays_disabled() {
        let mut cfg: TtsConfig = serde_json::from_str(r#"{"engine":"off","enabled":true}"#).unwrap();
        cfg.normalize();
        assert_eq!(cfg.engine, TtsEngine::Off);
        assert!(!cfg.enabled);
    }

    #[test]
    fn legacy_live_config_ignores_realtime_fields_and_keeps_silence() {
        let cfg: LiveConfig = serde_json::from_str(r#"{"kind":"qwen","endpoint":"wss://x","model":"m","keyAccount":"bailian","speak":true,"silenceMs":650}"#).unwrap();
        assert_eq!(cfg.silence_ms, 650);
        assert_eq!(LiveConfig::default().silence_ms, 1400);
    }

    #[test]
    fn legacy_live_silence_is_raised_to_sentence_friendly_default() {
        let mut c = AppConfig::default();
        c.live.silence_ms = 400;
        c.normalize();
        assert_eq!(c.live.silence_ms, 1400);
        c.live.silence_ms = 1800;
        c.normalize();
        assert_eq!(c.live.silence_ms, 1800);
    }

    #[test]
    fn legacy_stt_engines_deserialize_as_apple() {
        let local: SttConfig = serde_json::from_str(r#"{"engine":"local"}"#).unwrap();
        assert_eq!(local.engine, SttEngine::Apple);
        let server: SttConfig = serde_json::from_str(r#"{"engine":"server"}"#).unwrap();
        assert_eq!(server.engine, SttEngine::Apple);
        let cloud: SttConfig = serde_json::from_str(r#"{"engine":"cloud"}"#).unwrap();
        assert_eq!(cloud.engine, SttEngine::Cloud);
    }

    #[test]
    fn cloud_stt_tts_migrates_to_zero_config_defaults() {
        let mut c = AppConfig::default();
        c.stt.engine = SttEngine::Cloud;
        c.tts.engine = TtsEngine::Cloud;
        c.tts.enabled = false;
        c.normalize();
        assert_eq!(c.stt.engine, SttEngine::Apple);
        assert_eq!(c.tts.engine, TtsEngine::Edge);
        assert!(c.tts.enabled);
        assert_eq!(c.tts.edge_voice, "zh-CN-XiaoxiaoNeural");
    }

    #[test]
    fn provider_protocol_defaults_to_auto_and_roundtrips() {
        let d: ProviderConfig = serde_json::from_str(r#"{"provider":"anthropic","baseUrl":"https://api.anthropic.com/v1"}"#).unwrap();
        assert_eq!(d.protocol, ApiProtocol::Auto);
        let mut p = d.clone();
        p.protocol = ApiProtocol::OpenaiResponses;
        let s = serde_json::to_string(&p).unwrap();
        assert!(s.contains("\"protocol\":\"openai_responses\""), "{s}");
        let back: ProviderConfig = serde_json::from_str(&s).unwrap();
        assert_eq!(back.protocol, ApiProtocol::OpenaiResponses);
    }

    #[test]
    fn config_roundtrips_without_secrets() {
        let dir = std::env::temp_dir().join(format!("qingluo-cfg-{}", uuid::Uuid::new_v4()));
        let path = dir.join("config.json");
        let mut c = AppConfig::default();
        c.shortcut = "Alt+Shift+Q".into();
        c.mode = Mode::Guide;
        c.save(&path).unwrap();
        let loaded = AppConfig::load_or_default(&path);
        assert_eq!(loaded.shortcut, "Alt+Shift+Q");
        assert_eq!(loaded.mode, Mode::Guide);
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("api_key"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shortcut_validation_blocks_ime_and_system_combos() {
        for bad in ["Ctrl+Space", "Cmd+Space", "Win+Space", "Alt+Tab", "Cmd+Tab", "Ctrl", ""] {
            assert!(validate_shortcut(bad).is_err(), "{bad} should be rejected");
        }
        for ok in ["Alt+Space", "Alt+Shift+Q", "Ctrl+Alt+Q", "Ctrl+`"] {
            assert!(validate_shortcut(ok).is_ok(), "{ok} should be accepted");
        }
    }
    #[test]
    fn old_default_timeout_is_upgraded_to_new_default() {
        let dir = std::env::temp_dir().join(format!("qingluo-cfg-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let mut c = AppConfig::default();
        c.save(&path).unwrap();
        let raw = std::fs::read_to_string(&path).unwrap().replace("\"maxSeconds\": 240", "\"maxSeconds\": 120");
        std::fs::write(&path, raw).unwrap();
        let loaded = AppConfig::load_or_default(&path);
        assert_eq!(loaded.max_seconds, 240);
    }
}
