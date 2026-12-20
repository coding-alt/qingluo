use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Region {
    /// Mainland China provider, reachable without a VPN.
    Cn,
    /// Overseas provider; selecting it triggers a cross-border data notice.
    Overseas,
    /// Runs on this computer.
    Local,
    /// User supplied endpoint.
    Custom,
}

impl Region {
    pub fn label(&self) -> &'static str {
        match self {
            Region::Cn => "国内服务",
            Region::Overseas => "海外服务（数据出境）",
            Region::Local => "本机运行",
            Region::Custom => "自定义",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub label: String,
    pub vision: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct ProviderPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub short: &'static str,
    pub region: Region,
    pub base_url: &'static str,
    pub models: &'static [(&'static str, &'static str, bool)],
    pub key_url: &'static str,
    pub note: &'static str,
    pub needs_key: bool,
    pub color: &'static str,
}

pub const PRESETS: &[ProviderPreset] = &[
    ProviderPreset {
        id: "volcengine", name: "火山方舟 · 豆包", short: "火山", region: Region::Cn,
        base_url: "https://ark.cn-beijing.volces.com/api/v3",
        models: &[
            ("doubao-seed-1-6-vision-250815", "豆包 Seed 视觉", true),
            ("doubao-seed-1-6-flash-250815", "豆包 Seed 极速", true),
            ("doubao-seed-1-6-250615", "豆包 Seed", true),
            ("doubao-1-5-vision-pro-32k-250115", "豆包 1.5 视觉 Pro", true),
            ("doubao-1-5-pro-32k-250115", "豆包 1.5 Pro（纯文本）", false),
        ],
        key_url: "https://console.volcengine.com/ark/region:ark+cn-beijing/apiKey",
        note: "在火山方舟控制台创建 API Key；模型名也可直接填你在方舟创建的推理接入点 ID（ep-…）。",
        needs_key: true, color: "#3370FF",
    },
    ProviderPreset {
        id: "bailian", name: "阿里云百炼 · 通义千问", short: "百炼", region: Region::Cn,
        base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1",
        models: &[
            ("qwen3-vl-plus", "通义千问 VL Plus", true),
            ("qwen3-vl-flash", "通义千问 VL Flash", true),
            ("qwen-vl-max", "通义千问 VL Max", true),
            ("qwen-vl-plus", "通义千问 VL Plus（旧）", true),
            ("qwen-plus", "通义千问 Plus（纯文本）", false),
            ("qwen-max", "通义千问 Max（纯文本）", false),
            ("qwen-flash", "通义千问 Flash（纯文本）", false),
        ],
        key_url: "https://bailian.console.aliyun.com/?apiKey=1",
        note: "同一个百炼 Key 还可用于通义语音识别、CosyVoice 播报与 Qwen-Omni 实时模式（Live）。",
        needs_key: true, color: "#615CED",
    },
    ProviderPreset {
        id: "tencent", name: "腾讯混元", short: "腾讯", region: Region::Cn,
        base_url: "https://api.hunyuan.cloud.tencent.com/v1",
        models: &[
            ("hunyuan-turbos-vision-latest", "混元 Turbo S 视觉", true),
            ("hunyuan-vision", "混元视觉", true),
            ("hunyuan-turbos-latest", "混元 Turbo S（纯文本）", false),
            ("hunyuan-t1-latest", "混元 T1（纯文本）", false),
            ("hunyuan-large", "混元 Large（纯文本）", false),
        ],
        key_url: "https://console.cloud.tencent.com/hunyuan/api-key",
        note: "在腾讯云混元控制台创建 API Key。模型列表以控制台开通情况为准。",
        needs_key: true, color: "#0052D9",
    },
    ProviderPreset {
        id: "deepseek", name: "DeepSeek 深度求索", short: "DS", region: Region::Cn,
        base_url: "https://api.deepseek.com/v1",
        models: &[
            ("deepseek-chat", "DeepSeek Chat（纯文本）", false),
            ("deepseek-reasoner", "DeepSeek Reasoner（纯文本）", false),
        ],
        key_url: "https://platform.deepseek.com/api_keys",
        note: "DeepSeek 官方模型为纯文本：选它时轻落用 OCR 文本 + 元素树规划，看不到截图，定位精度会下降。",
        needs_key: true, color: "#4D6BFE",
    },
    ProviderPreset {
        id: "zhipu", name: "智谱 GLM", short: "智谱", region: Region::Cn,
        base_url: "https://open.bigmodel.cn/api/paas/v4",
        models: &[
            ("glm-4.6v", "GLM-4.6V", true),
            ("glm-4.5v", "GLM-4.5V", true),
            ("glm-4v-plus", "GLM-4V Plus", true),
            ("glm-4-flash", "GLM-4 Flash（纯文本）", false),
        ],
        key_url: "https://open.bigmodel.cn/usercenter/apikeys",
        note: "在智谱开放平台创建 API Key。",
        needs_key: true, color: "#3859FF",
    },
    ProviderPreset {
        id: "minimax", name: "MiniMax", short: "MiniMax", region: Region::Cn,
        base_url: "https://api.minimaxi.com/v1",
        models: &[
            ("MiniMax-VL-01", "MiniMax VL 视觉", true),
            ("MiniMax-M2", "MiniMax M2（纯文本）", false),
            ("MiniMax-Text-01", "MiniMax Text（纯文本）", false),
        ],
        key_url: "https://platform.minimaxi.com/user-center/basic-information/interface-key",
        note: "在 MiniMax 开放平台创建接口密钥。",
        needs_key: true, color: "#FF5A3C",
    },
    ProviderPreset {
        id: "kimi", name: "Kimi 月之暗面", short: "Kimi", region: Region::Cn,
        base_url: "https://api.moonshot.cn/v1",
        models: &[
            ("kimi-latest", "Kimi Latest（视觉）", true),
            ("moonshot-v1-8k-vision-preview", "Moonshot 视觉 8K", true),
            ("kimi-k2-0905-preview", "Kimi K2（纯文本）", false),
            ("moonshot-v1-auto", "Moonshot Auto（纯文本）", false),
        ],
        key_url: "https://platform.moonshot.cn/console/api-keys",
        note: "在月之暗面开放平台创建 API Key。",
        needs_key: true, color: "#0F0F0F",
    },
    ProviderPreset {
        id: "siliconflow", name: "硅基流动 SiliconFlow", short: "硅基", region: Region::Cn,
        base_url: "https://api.siliconflow.cn/v1",
        models: &[
            ("Qwen/Qwen3-VL-32B-Instruct", "Qwen3-VL 32B", true),
            ("Qwen/Qwen2.5-VL-72B-Instruct", "Qwen2.5-VL 72B", true),
            ("THUDM/GLM-4.1V-9B-Thinking", "GLM-4.1V 9B", true),
            ("deepseek-ai/DeepSeek-V3", "DeepSeek V3（纯文本）", false),
            ("moonshotai/Kimi-K2-Instruct", "Kimi K2（纯文本）", false),
        ],
        key_url: "https://cloud.siliconflow.cn/account/ak",
        note: "硅基流动同时提供 SenseVoice 转写与 CosyVoice 播报，可一个 Key 打通规划与语音。",
        needs_key: true, color: "#6E56CF",
    },
    ProviderPreset {
        id: "qianfan", name: "百度千帆 · 文心", short: "千帆", region: Region::Cn,
        base_url: "https://qianfan.baidubce.com/v2",
        models: &[
            ("ernie-4.5-vl-424b-a47b", "文心 4.5 VL", true),
            ("ernie-4.5-turbo-128k", "文心 4.5 Turbo（纯文本）", false),
            ("ernie-4.5-8k-preview", "文心 4.5（纯文本）", false),
        ],
        key_url: "https://console.bce.baidu.com/iam/#/iam/apikey/list",
        note: "在百度智能云控制台创建 API Key（千帆 v2 接口）。",
        needs_key: true, color: "#2932E1",
    },
    ProviderPreset {
        id: "custom", name: "自定义（OpenAI 兼容）", short: "自定义", region: Region::Custom,
        base_url: "",
        models: &[],
        key_url: "",
        note: "填写任意 OpenAI 兼容服务的 Base URL、模型名与 API Key；Key 可留空（例如本机服务）。",
        needs_key: false, color: "#5F6368",
    },
    ProviderPreset {
        id: "ollama", name: "Ollama（本机）", short: "Ollama", region: Region::Local,
        base_url: "http://127.0.0.1:11434/v1",
        models: &[
            ("qwen3-vl:8b", "Qwen3-VL 8B", true),
            ("qwen2.5vl:7b", "Qwen2.5-VL 7B", true),
            ("glm4:9b", "GLM-4 9B（纯文本）", false),
            ("deepseek-r1:8b", "DeepSeek R1 8B（纯文本）", false),
        ],
        key_url: "https://ollama.com/download",
        note: "需要先在本机启动 Ollama；全部内容留在本机。模型名以 `ollama list` 为准。",
        needs_key: false, color: "#111111",
    },
    ProviderPreset {
        id: "lmstudio", name: "LM Studio（本机）", short: "LM Studio", region: Region::Local,
        base_url: "http://127.0.0.1:1234/v1",
        models: &[],
        key_url: "https://lmstudio.ai/",
        note: "在 LM Studio 中开启本地服务器（默认端口 1234），模型名以服务器显示的为准。",
        needs_key: false, color: "#4F46E5",
    },
    ProviderPreset {
        id: "openai", name: "OpenAI", short: "OpenAI", region: Region::Overseas,
        base_url: "https://api.openai.com/v1",
        models: &[("gpt-4.1", "GPT-4.1", true), ("gpt-4o", "GPT-4o", true), ("gpt-4o-mini", "GPT-4o mini", true), ("o4-mini", "o4-mini", true)],
        key_url: "https://platform.openai.com/api-keys",
        note: "海外服务：屏幕与文本将出境发送到 OpenAI，需要你单独确认。",
        needs_key: true, color: "#10A37F",
    },
    ProviderPreset {
        id: "anthropic", name: "Anthropic Claude", short: "Claude", region: Region::Overseas,
        base_url: "https://api.anthropic.com/v1",
        models: &[("claude-sonnet-4-5", "Claude Sonnet 4.5", true), ("claude-opus-4-1", "Claude Opus 4.1", true)],
        key_url: "https://console.anthropic.com/settings/keys",
        note: "海外服务：使用 Anthropic Messages 协议，需单独确认数据出境。",
        needs_key: true, color: "#D97757",
    },
    ProviderPreset {
        id: "gemini", name: "Google Gemini", short: "Gemini", region: Region::Overseas,
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
        models: &[("gemini-2.5-pro", "Gemini 2.5 Pro", true), ("gemini-2.5-flash", "Gemini 2.5 Flash", true)],
        key_url: "https://aistudio.google.com/apikey",
        note: "海外服务：需要单独确认数据出境；中国大陆网络通常无法直连。",
        needs_key: true, color: "#4285F4",
    },
    ProviderPreset {
        id: "openrouter", name: "OpenRouter", short: "OpenRouter", region: Region::Overseas,
        base_url: "https://openrouter.ai/api/v1",
        models: &[("anthropic/claude-sonnet-4.5", "Claude Sonnet 4.5", true), ("google/gemini-2.5-flash", "Gemini 2.5 Flash", true), ("openai/gpt-4.1", "GPT-4.1", true)],
        key_url: "https://openrouter.ai/keys",
        note: "海外聚合服务：需要单独确认数据出境。",
        needs_key: true, color: "#6467F2",
    },
    ProviderPreset {
        id: "demo", name: "演示模型（离线）", short: "演示", region: Region::Local,
        base_url: "",
        models: &[("demo:scripted", "离线演示脚本", false)],
        key_url: "",
        note: "不需要网络与 Key，用脚本演示预演、确认与停止流程。",
        needs_key: false, color: "#34A853",
    },
];

pub fn preset(id: &str) -> Option<&'static ProviderPreset> {
    let id = id.to_ascii_lowercase();
    PRESETS.iter().find(|p| p.id == id || p.id == format!("{id}:") || p.short.eq_ignore_ascii_case(&id) && p.id != "custom")
}

pub fn preset_by_id(id: &str) -> Option<&'static ProviderPreset> {
    let id = id.to_ascii_lowercase();
    PRESETS.iter().find(|p| p.id == id)
}

pub fn curated_models(id: &str) -> Vec<ModelInfo> {
    preset_by_id(id).map(|p| p.models.iter().map(|(id, label, vision)| ModelInfo { id: id.to_string(), label: label.to_string(), vision: *vision }).collect()).unwrap_or_default()
}

/// Heuristic for model ids we don't have metadata for (e.g. fetched from a provider's /models).
pub fn guess_vision(model: &str) -> bool {
    let m = model.to_ascii_lowercase();
    const TEXT_ONLY: &[&str] = &[
        "deepseek-chat", "deepseek-reasoner", "deepseek-v3", "deepseek-r1", "deepseek-v2", "deepseek-coder",
        "kimi-k2", "moonshot-v1-8k\"", "moonshot-v1-auto", "glm-4-flash", "glm-4-air", "glm-4-plus", "qwen-plus", "qwen-max", "qwen-flash", "qwen-turbo", "qwen3-8b", "qwen3-14b", "qwen3-32b",
        "hunyuan-turbos-latest", "hunyuan-t1", "hunyuan-large", "minimax-m2", "minimax-text", "ernie-4.5-turbo", "ernie-4.5-8k", "ernie-speed", "ernie-lite", "text-only", "text_only", "-text-", "embedding", "rerank", "whisper", "tts", "asr", "audio", "realtime", "transcribe",
        "moonshot-v1-8k", "moonshot-v1-32k", "moonshot-v1-128k", "qwq", "math",
    ];
    for t in TEXT_ONLY {
        if m.contains(t) { return false; }
    }
    true
}

pub fn vision_for(preset_id: &str, model: &str) -> bool {
    for (id, _, vision) in curated_models(preset_id).iter().map(|m| (m.id.clone(), m.label.clone(), m.vision)) {
        if id.eq_ignore_ascii_case(model.trim()) { return vision; }
    }
    // Demo provider is scripted; it doesn't really need images.
    if preset_id == "demo" { return false; }
    guess_vision(model)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_required_chinese_providers_exist_plus_custom() {
        for id in ["volcengine", "bailian", "tencent", "deepseek", "zhipu", "minimax", "kimi", "siliconflow", "qianfan", "custom"] {
            let p = preset_by_id(id).unwrap_or_else(|| panic!("missing preset {id}"));
            assert!(!p.name.is_empty());
            if id != "custom" { assert!(!p.base_url.is_empty(), "{id} needs base url"); }
            if matches!(p.region, Region::Cn) { assert!(p.needs_key); assert!(!p.key_url.is_empty()); }
        }
        assert_eq!(preset_by_id("custom").unwrap().region, Region::Custom);
        let cn = PRESETS.iter().filter(|p| p.region == Region::Cn).count();
        assert!(cn >= 9);
    }

    #[test]
    fn vision_capabilities_are_conservative() {
        assert!(vision_for("bailian", "qwen3-vl-plus"));
        assert!(!vision_for("deepseek", "deepseek-chat"));
        assert!(!vision_for("deepseek", "deepseek-reasoner"));
        assert!(vision_for("zhipu", "glm-4.6v"));
        assert!(!vision_for("kimi", "kimi-k2-0905-preview"));
        assert!(vision_for("kimi", "kimi-latest"));
        assert!(!guess_vision("text-embedding-3-large"));
        assert!(!guess_vision("deepseek-ai/DeepSeek-V3"));
        assert!(guess_vision("some-new-vl-model"));
    }

    #[test]
    fn curated_models_are_listed_with_labels() {
        let m = curated_models("volcengine");
        assert!(m.len() >= 3);
        assert!(m.iter().any(|x| x.vision));
        assert!(curated_models("custom").is_empty());
    }
}

/// JSON view of a preset for the UI (service cards, model dropdowns, key links).
pub fn preset_to_json(p: &ProviderPreset) -> serde_json::Value {
    serde_json::json!({
        "id": p.id,
        "name": p.name,
        "short": p.short,
        "region": p.region,
        "regionLabel": p.region.label(),
        "baseUrl": p.base_url,
        "keyUrl": p.key_url,
        "note": p.note,
        "needsKey": p.needs_key,
        "color": p.color,
        "models": p.models.iter().map(|(id, label, vision)| serde_json::json!({"id": id, "label": label, "vision": vision})).collect::<Vec<_>>(),
    })
}

pub fn presets_view() -> Vec<serde_json::Value> {
    PRESETS.iter().map(preset_to_json).collect()
}
