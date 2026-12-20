use super::{ChatBackend, ChatRequest, ProviderError, StreamEvent};
use std::future::Future;
use std::pin::Pin;
use tokio::sync::mpsc::UnboundedSender;

/// Offline scripted model used when no API key is configured (and in tests).
/// It never touches the network. The core forces tasks planned by Demo into DryRun.
#[derive(Debug, Default, Clone)]
pub struct DemoProvider;

pub fn extract_prompt(user_text: &str) -> String {
    user_text.lines().find_map(|l| l.strip_prefix("用户请求：")).unwrap_or("").trim().to_string()
}

pub fn demo_script(prompt: &str) -> Vec<String> {
    let p = prompt.trim();
    let has = |words: &[&str]| words.iter().any(|w| p.contains(w));
    if has(&["发送", "发给", "发消息", "发微信", "发个消息", "回复", "告诉"]) {
        let text = if has(&["开会", "会议"]) { "下午三点开会，收到请回复" } else { "你好，这是轻落演示消息" };
        return vec![
            "focus #0".into(),
            format!("type #0 \"{text}\""),
            "press #1".into(),
            "done \"消息已发送（演示）\"".into(),
        ];
    }
    if has(&["支付", "付款", "下单", "买", "转账", "红包", "充值"]) {
        return vec![
            "say \"这是离线演示：涉及付款的操作会先弹出确认，不会真的扣款。\"".into(),
            "done \"演示结束\"".into(),
        ];
    }
    if has(&["滚", "翻页", "往下", "往上", "往下翻"]) {
        return vec!["scroll 640 360 0 576".into(), "done \"已向下滚动一屏（演示）\"".into()];
    }
    if let Some(rest) = p.strip_prefix("打开") {
        let target = rest.trim_matches(|c: char| c == '。' || c == '！' || c == ' ' || c == '，');
        let target = if target.is_empty() { "微信" } else { target };
        return vec![format!("open \"{target}\""), format!("done \"已打开「{target}」（演示）\"")];
    }
    if has(&["总结", "解释", "这是什么", "看一下", "看看", "屏幕", "翻译"]) {
        return vec![
            "say \"这是轻落离线演示：配置国产模型 Key 后，我会根据屏幕给出真实回答。\"".into(),
            "card 120 140 \"轻落演示\\n\\n配置任意国产模型 Key 后，我会真正理解屏幕并一步步操作。\\n现在是预演模式：只提示位置，不会点击或输入。\"".into(),
            "done \"演示完成\"".into(),
        ];
    }
    vec![
        "say \"你好，我是轻落。当前是离线演示模式，不会真的操作电脑。\"".into(),
        "card 120 140 \"欢迎使用轻落\\n\\n1. 在「设置 → 模型服务」选择国产模型并填入 API Key\\n2. 按住 Alt+Space 说话，或在首页输入任务\\n3. 重要操作会先弹出确认，Esc 连按两次随时停止\"".into(),
        "done \"演示完成\"".into(),
    ]
}

impl ChatBackend for DemoProvider {
    fn stream_chat<'a>(&'a self, req: ChatRequest, tx: UnboundedSender<StreamEvent>) -> Pin<Box<dyn Future<Output = Result<(), ProviderError>> + Send + 'a>> {
        Box::pin(async move {
            let prompt = extract_prompt(&req.user_text);
            let lines = demo_script(&prompt);
            for line in lines {
                let _ = tx.send(StreamEvent::Delta(format!("{line}\n")));
                tokio::task::yield_now().await;
            }
            let _ = tx.send(StreamEvent::Done);
            Ok(())
        })
    }
    fn complete<'a>(&'a self, _req: ChatRequest) -> Pin<Box<dyn Future<Output = Result<String, ProviderError>> + Send + 'a>> {
        Box::pin(async { Ok("{\"for_me\": true, \"risky\": false, \"done\": true}".into()) })
    }
    fn name(&self) -> String { "演示模型（离线）".into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_covers_send_scroll_open_and_default() {
        let send = demo_script("给文件传输助手发消息说下午开会");
        assert!(send.iter().any(|l| l.starts_with("type #0")));
        assert!(send.iter().any(|l| l == "press #1"));
        assert!(send.last().unwrap().starts_with("done"));
        assert_eq!(demo_script("往下滚")[0], "scroll 640 360 0 576");
        assert_eq!(demo_script("打开微信").last().unwrap(), "done \"已打开「微信」（演示）\"");
        let d = demo_script("随便聊聊");
        assert!(d.iter().any(|l| l.starts_with("card")));
    }
}
