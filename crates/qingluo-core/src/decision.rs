use crate::providers::{ChatBackend, ChatRequest};
use crate::safety::RiskJudgement;
use crate::config::DeciderMode;
use std::sync::Arc;

const NAME_WORDS: &[&str] = &["小落", "轻落", "qingluo"];
const COMMAND_STARTS: &[&str] = &[
    "打开", "启动", "关闭", "关掉", "退出", "点击", "点这里", "点一下", "双击", "右键", "输入", "打字", "按下", "按",
    "滚动", "往下", "往上", "向下", "向上", "回到", "翻页", "下一页", "上一页", "搜索", "搜一下", "百度", "查一下", "发送",
    "发给", "回复", "删除", "清空", "卸载", "帮我", "请", "麻烦", "把", "给", "在", "看", "总", "解释", "翻译", "写",
    "创建", "新建", "保存", "下载", "放大", "缩小", "下一个", "上一个", "再来", "继续", "运行", "整理", "检查", "填",
    "选", "买", "付款", "支付", "充值", "订", "预约", "总结", "告诉", "go", "open", "click", "scroll", "type", "press",
];

pub fn local_is_for_me(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() { return false; }
    if NAME_WORDS.iter().any(|w| t.to_ascii_lowercase().contains(w)) { return true; }
    COMMAND_STARTS.iter().any(|w| t.to_ascii_lowercase().starts_with(w))
}

pub fn local_risk(cmd_label: &str) -> Option<RiskJudgement> {
    let l = cmd_label.to_ascii_lowercase();
    let hit = |words: &[&str]| words.iter().any(|w| l.contains(w));
    if hit(&["send", "submit", "publish", "发送", "提交", "发布", "回复"]) {
        return Some(RiskJudgement { risky: true, category: Some("send".into()), reason: "这一步可能会发送或发布内容".into() });
    }
    if hit(&["pay", "buy", "checkout", "支付", "付款", "下单", "购买", "转账", "红包"]) {
        return Some(RiskJudgement { risky: true, category: Some("payment".into()), reason: "这一步可能涉及付款或下单".into() });
    }
    if hit(&["delete", "remove", "uninstall", "删除", "卸载", "清空", "格式化"]) {
        return Some(RiskJudgement { risky: true, category: Some("delete".into()), reason: "这一步可能会删除内容".into() });
    }
    None
}

pub struct DecisionEngine {
    mode: DeciderMode,
    backend: Option<Arc<dyn ChatBackend>>,
    model: String,
}

impl DecisionEngine {
    pub fn local() -> Self { Self { mode: DeciderMode::Local, backend: None, model: String::new() } }

    pub fn llm(backend: Arc<dyn ChatBackend>, model: String) -> Self {
        Self { mode: DeciderMode::Llm, backend: Some(backend), model }
    }

    pub fn mode(&self) -> DeciderMode { self.mode }

    async fn ask_json(&self, system: &str, user: &str) -> Option<serde_json::Value> {
        if self.mode != DeciderMode::Llm { return None; }
        let backend = self.backend.as_ref()?;
        let req = ChatRequest { model: self.model.clone(), system: Some(system.to_string()), user_text: user.to_string(), images: vec![], max_tokens: 160, temperature: 0.0, json_mode: true };
        let text = tokio::time::timeout(std::time::Duration::from_secs(8), backend.complete(req)).await.ok()?.ok()?;
        extract_json(&text)
    }

    /// Decide whether a (partial) utterance is addressed to Qingluo.
    pub async fn is_for_me(&self, text: &str) -> bool {
        let local = local_is_for_me(text);
        if local || self.mode == DeciderMode::Local || text.trim().chars().count() < 2 { return local; }
        let sys = "你是语音助手的地址判断器。判断用户这句话是不是在对桌面助手「轻落（小落）」说话或下达电脑操作请求。只输出 JSON：{\"for_me\": true} 或 {\"for_me\": false}。";
        match self.ask_json(sys, &format!("用户说：{text}")).await.and_then(|v| v.get("for_me").and_then(|b| b.as_bool())) {
            Some(b) => b,
            None => local,
        }
    }

    /// Ask the model whether the step is risky. Local mode returns None (rule-based gate still applies).
    pub async fn risk(&self, cmd: &str, prompt: &str, app: Option<&str>, label: Option<&str>) -> Option<RiskJudgement> {
        if self.mode != DeciderMode::Llm { return None; }
        let sys = "你是桌面操作的风险判断器。判断这一步是否可能发送消息/邮件、删除内容、付款下单转账、输入密码等不可撤销或敏感的操作。只输出 JSON：{\"risky\": true|false, \"category\": \"send|delete|payment|credentials|system|other\", \"reason\": \"一句中文理由\"}。普通点击、输入、滚动、切换标签都不算风险。";
        let user = format!("用户任务：{prompt}\n目标应用：{}\n点击/操作的元素文字：{}\n即将执行的命令：{cmd}", app.unwrap_or("未限定"), label.unwrap_or("未知"));
        let v = self.ask_json(sys, &user).await?;
        let risky = v.get("risky").and_then(|b| b.as_bool()).unwrap_or(false);
        Some(RiskJudgement {
            risky,
            category: v.get("category").and_then(|c| c.as_str()).map(|s| s.to_string()),
            reason: v.get("reason").and_then(|r| r.as_str()).unwrap_or("").to_string(),
        })
    }

    /// Ask whether the task is done given the planner's summary.
    pub async fn is_done(&self, prompt: &str, summary: &str) -> bool {
        if summary.trim().is_empty() { return false; }
        if self.mode == DeciderMode::Local { return true; }
        let sys = "你是任务完成判断器。根据用户请求与助手给出的完成摘要判断任务是否真的完成。只输出 JSON：{\"done\": true|false}。";
        match self.ask_json(sys, &format!("用户请求：{prompt}\n完成摘要：{summary}")).await.and_then(|v| v.get("done").and_then(|b| b.as_bool())) {
            Some(b) => b,
            None => true,
        }
    }
}

pub fn extract_json(text: &str) -> Option<serde_json::Value> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end <= start { return None; }
    serde_json::from_str(&text[start..=end]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{ProviderError, StreamEvent};
    use std::future::Future;
    use std::pin::Pin;
    use tokio::sync::mpsc::UnboundedSender;

    struct FixedBackend(String);
    impl ChatBackend for FixedBackend {
        fn stream_chat<'a>(&'a self, _req: ChatRequest, _tx: UnboundedSender<StreamEvent>) -> Pin<Box<dyn Future<Output = Result<(), ProviderError>> + Send + 'a>> { Box::pin(async { Ok(()) }) }
        fn complete<'a>(&'a self, _req: ChatRequest) -> Pin<Box<dyn Future<Output = Result<String, ProviderError>> + Send + 'a>> { let s = self.0.clone(); Box::pin(async move { Ok(s) }) }
        fn name(&self) -> String { "fixed".into() }
    }

    #[test]
    fn local_address_detection_accepts_name_and_commands() {
        assert!(local_is_for_me("小落，帮我打开微信"));
        assert!(local_is_for_me("往下滚一屏"));
        assert!(local_is_for_me("打开B站"));
        assert!(local_is_for_me("帮我给张三发消息"));
        assert!(!local_is_for_me("今天天气真不错"));
        assert!(!local_is_for_me(""));
    }

    #[tokio::test]
    async fn llm_address_and_risk_parse_json() {
        let d = DecisionEngine::llm(Arc::new(FixedBackend("{\"for_me\": false}".into())), "m".into());
        assert!(!d.is_for_me("今天天气真不错").await);
        let d2 = DecisionEngine::llm(Arc::new(FixedBackend("```json\n{\"risky\": true, \"category\": \"payment\", \"reason\": \"可能扣款\"}\n```".into())), "m".into());
        let r = d2.risk("click 10 10", "看看", Some("支付宝"), Some("确认")).await.unwrap();
        assert!(r.risky);
        assert_eq!(r.category.as_deref(), Some("payment"));
        assert!(r.reason.contains("扣款"));
    }

    #[tokio::test]
    async fn llm_failures_fall_back_to_local_heuristics() {
        struct Broken;
        impl ChatBackend for Broken {
            fn stream_chat<'a>(&'a self, _req: ChatRequest, _tx: UnboundedSender<StreamEvent>) -> Pin<Box<dyn Future<Output = Result<(), ProviderError>> + Send + 'a>> { Box::pin(async { Err(ProviderError::new("down")) }) }
            fn complete<'a>(&'a self, _req: ChatRequest) -> Pin<Box<dyn Future<Output = Result<String, ProviderError>> + Send + 'a>> { Box::pin(async { Err(ProviderError::new("down")) }) }
            fn name(&self) -> String { "broken".into() }
        }
        let d = DecisionEngine::llm(Arc::new(Broken), "m".into());
        assert!(d.is_for_me("小落，打开微信").await);
        assert!(!d.is_for_me("今天天气真不错").await);
        assert!(d.risk("click", "x", None, None).await.is_none());
        assert!(d.is_done("x", "已完成").await);
    }
}
