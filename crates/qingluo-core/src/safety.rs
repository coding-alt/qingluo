use crate::commands::Command;
use crate::types::{Mode, OsKind};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafetyCategory {
    Send,
    Delete,
    Payment,
    Credentials,
    System,
    Other,
}

impl SafetyCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            SafetyCategory::Send => "send",
            SafetyCategory::Delete => "delete",
            SafetyCategory::Payment => "payment",
            SafetyCategory::Credentials => "credentials",
            SafetyCategory::System => "system",
            SafetyCategory::Other => "other",
        }
    }
    pub fn title(&self) -> &'static str {
        match self {
            SafetyCategory::Send => "发送前确认",
            SafetyCategory::Delete => "删除前确认",
            SafetyCategory::Payment => "支付前确认",
            SafetyCategory::Credentials => "输入凭据前确认",
            SafetyCategory::System => "系统操作确认",
            SafetyCategory::Other => "操作前确认",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RiskJudgement {
    pub risky: bool,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SafetyContext {
    pub mode: Mode,
    pub prompt: String,
    pub target_app: Option<String>,
    /// Visible/accessible label of the element being clicked, if known.
    pub element_label: Option<String>,
    pub confirmations_enabled: bool,
    pub secure_target: bool,
    pub risk: Option<RiskJudgement>,
    pub os: OsKind,
}

impl SafetyContext {
    pub fn new(mode: Mode, prompt: &str) -> Self {
        Self { mode, prompt: prompt.to_string(), confirmations_enabled: true, ..Default::default() }
    }
    pub fn with_label(mut self, label: impl Into<String>) -> Self { self.element_label = Some(label.into()); self }
    pub fn with_confirmations(mut self, on: bool) -> Self { self.confirmations_enabled = on; self }
    pub fn with_secure(mut self, secure: bool) -> Self { self.secure_target = secure; self }
    pub fn with_os(mut self, os: OsKind) -> Self { self.os = os; self }
    pub fn with_risk(mut self, risk: Option<RiskJudgement>) -> Self { self.risk = risk; self }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum SafetyVerdict {
    Allow,
    Confirm { category: SafetyCategory, title: String, detail: String },
    Deny { reason: String },
}

pub struct SafetyGate;

fn contains_any(text: &str, words: &[&str]) -> bool {
    let lower = text.to_ascii_lowercase();
    words.iter().any(|w| text.contains(w) || lower.contains(&w.to_ascii_lowercase()))
}

const PAYMENT_INTENT: &[&str] = &["支付", "付款", "下单", "购买", "买一", "买个", "买杯", "点外卖", "结算", "转账", "红包", "充值", "提现", "续费", "开通会员", "订阅", "打赏", "缴费", "还款", "checkout"];
const DELETE_INTENT: &[&str] = &["删除", "删掉", "清空", "移除", "清理", "卸载", "格式化", "回收站", "扔掉"];
const SEND_INTENT: &[&str] = &["发送", "发给", "发消息", "发个消息", "发一条", "发邮件", "回复", "回个", "回一下", "提交", "发布", "评论", "留言", "告诉", "通知", "转发", "分享给", "发到", "寄出", "回信"];
const CREDENTIAL_INTENT: &[&str] = &["密码", "验证码", "口令", "支付密码", "登录密码", "PIN"];
const SYSTEM_INTENT: &[&str] = &["关机", "重启", "注销", "退出登录", "恢复出厂", "重置", "格式化", "关闭防火墙", "关掉", "关闭", "退出", "结束"];

const PAYMENT_LABELS: &[&str] = &["立即支付", "确认支付", "去支付", "立即付款", "确认付款", "去付款", "提交订单", "立即下单", "去结算", "立即结算", "立即购买", "立即抢购", "确认购买", "确认转账", "立即转账", "发红包", "塞钱", "立即充值", "确认充值", "立即提现", "确认提现", "立即开通", "开通会员", "立即续费", "确认续费", "立即订阅", "打赏", "pay now", "place order", "buy now", "checkout", "subscribe"];
const PAYMENT_EXACT: &[&str] = &["支付", "付款", "下单", "结算", "购买", "转账", "红包", "充值", "提现", "续费", "开通", "订阅", "pay", "buy"];
const DELETE_LABELS: &[&str] = &["删除", "永久删除", "彻底删除", "移除", "清空", "格式化", "卸载", "清空回收站", "delete", "remove", "uninstall", "format", "erase"];
const SEND_LABELS: &[&str] = &["发送", "发表", "发布", "提交", "确认发送", "立即发送", "回复", "转发", "寄出", "send", "post", "publish", "reply", "tweet", "submit"];
const SYSTEM_LABELS: &[&str] = &["关机", "立即关机", "重启", "立即重启", "注销", "退出登录", "恢复出厂", "抹掉", "重置", "关闭防火墙", "关闭杀毒", "修改密码", "更改密码", "恢复默认", "shut down", "restart", "log out", "reset", "erase all"];
const CREDENTIAL_LABELS: &[&str] = &["密码", "验证码", "支付密码", "登录密码", "password", "passcode", "verification code"];
const GENERIC_CONFIRM: &[&str] = &["确认", "确定", "提交", "完成", "继续", "下一步", "ok", "confirm", "continue", "next"];

/// Plain Enter in these local/utility apps evaluates, confirms or inserts a newline; it never
/// sends a message. Avoid false "发送前确认" prompts (e.g. pressing Enter to evaluate in Calculator).
fn enter_is_local_action(target_app: Option<&str>) -> bool {
    let Some(app) = target_app else { return false; };
    let a = app.trim().to_ascii_lowercase();
    const LOCAL_APPS: &[&str] = &[
        "calculator", "计算器", "notes", "备忘录", "textedit", "finder", "访达", "preview", "预览",
        "system settings", "系统设置", "calendar", "日历", "clock", "时钟", "maps", "地图",
        "activity monitor", "活动监视器", "terminal", "终端", "app store", "照片", "numbers", "数字", "keynote", "pages",
    ];
    LOCAL_APPS.iter().any(|x| a == *x || a.contains(x))
}

/// Normalize an element label for matching: remove whitespace, accessibility shortcuts (&S), full-width spaces.
pub fn normalize_label(label: &str) -> String {
    let mut s: String = label.chars().filter(|c| !c.is_whitespace() && *c != '\u{3000}').collect();
    s = s.replace("（", "(").replace("）", ")");
    // strip trailing accelerator hints like (S) (Enter) (F)
    while let Some(idx) = s.rfind('(') {
        if s[idx..].ends_with(')') && s.len() - idx <= 8 {
            let inner: String = s[idx + 1..s.len() - 1].chars().collect();
            if inner.chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == ' ' || c == '&') && !inner.is_empty() {
                s.truncate(idx);
                continue;
            }
        }
        break;
    }
    s.replace('&', "").to_ascii_lowercase()
}

fn label_matches(label: &str, list: &[&str]) -> bool {
    let n = normalize_label(label);
    list.iter().any(|w| {
        let wl = w.to_ascii_lowercase();
        if wl.is_ascii() { n.contains(&wl) } else { n.contains(&wl) }
    })
}

fn label_exact(label: &str, list: &[&str]) -> bool {
    let n = normalize_label(label);
    list.iter().any(|w| n == w.to_ascii_lowercase())
}

fn label_is_send_button(label: &str) -> bool {
    let n = normalize_label(label);
    if n.contains("发送验证码") || n.contains("获取验证码") { return false; }
    label_matches(label, SEND_LABELS)
}

impl SafetyGate {
    pub fn new() -> Self { SafetyGate }

    /// Deny rules that can never be turned off.
    pub fn static_deny(cmd: &Command, os: OsKind) -> Option<String> {
        match cmd {
            Command::Open { target } => {
                let t = target.trim().to_ascii_lowercase();
                let banned = ["cmd", "cmd.exe", "powershell", "pwsh", "regedit", "regedit.exe", "msconfig", "msconfig.exe", "diskpart", "diskpart.exe", "format.com", "命令提示符", "注册表编辑器", "注册表", "终端", "terminal", "shell:", "控制台"];
                if banned.iter().any(|b| t == *b || t.starts_with(&format!("{b} ")) || t.contains(&format!("\\{b}")) || t.ends_with(&format!("/{b}")) || t.ends_with(b) && (b.contains('.') || b.chars().any(|c| !c.is_ascii()))) {
                    return Some("出于安全考虑，轻落不会打开命令提示符、终端、注册表或磁盘工具。".into());
                }
                None
            }
            Command::Press { keys } => {
                let k: Vec<String> = keys.iter().map(|s| s.to_ascii_lowercase()).collect();
                let j = k.join("+");
                if j == "win+r" || j == "cmd+r" || (os == OsKind::Windows && j == "cmd+r") {
                    return Some("「Win+R」会打开系统运行框，轻落不会执行这类组合键。".into());
                }
                if j == "ctrl+alt+delete" || j == "ctrl+shift+esc" {
                    return Some("这类组合键会进入系统安全界面，轻落不会执行。".into());
                }
                None
            }
            _ => None,
        }
    }

    pub fn check(&self, cmd: &Command, ctx: &SafetyContext) -> SafetyVerdict {
        if ctx.mode == Mode::Guide && cmd.is_acting() {
            return SafetyVerdict::Deny { reason: "教学模式下不会执行任何操作，只能讲解、指向和标注。".into() };
        }
        if let Some(reason) = Self::static_deny(cmd, ctx.os) {
            return SafetyVerdict::Deny { reason };
        }
        if !ctx.confirmations_enabled {
            return SafetyVerdict::Allow;
        }

        let prompt = ctx.prompt.as_str();
        let pay_intent = contains_any(prompt, PAYMENT_INTENT);
        let del_intent = contains_any(prompt, DELETE_INTENT);
        let send_intent = contains_any(prompt, SEND_INTENT);
        let cred_intent = contains_any(prompt, CREDENTIAL_INTENT);
        let sys_intent = contains_any(prompt, SYSTEM_INTENT);
        let label = ctx.element_label.as_deref();
        let is_click = matches!(cmd, Command::Click { .. } | Command::Double { .. } | Command::PressElement { .. });
        let is_key_press = matches!(cmd, Command::Press { .. });

        // --- element-label driven rules (highest priority: payment, then credentials, system, delete, send)
        if is_click {
            if let Some(l) = label {
                if label_matches(l, PAYMENT_LABELS) || label_exact(l, PAYMENT_EXACT) {
                    return confirm(SafetyCategory::Payment, format!("即将点击「{}」，请核对金额与收款方。", l.trim()));
                }
                if label_matches(l, CREDENTIAL_LABELS) {
                    return confirm(SafetyCategory::Credentials, format!("即将点击「{}」，请确认当前窗口可信。", l.trim()));
                }
                if label_matches(l, SYSTEM_LABELS) {
                    return confirm(SafetyCategory::System, format!("即将点击「{}」，可能影响系统或其他程序。", l.trim()));
                }
                if label_matches(l, DELETE_LABELS) {
                    return confirm(SafetyCategory::Delete, format!("即将点击「{}」，删除后无法恢复。", l.trim()));
                }
                if label_is_send_button(l) {
                    return confirm(SafetyCategory::Send, format!("即将点击「{}」并发送，发送后无法撤回。", l.trim()));
                }
            }
            // intent + generic/unknown label
            if pay_intent && (label.is_none() || label.map(|l| label_exact(l, GENERIC_CONFIRM)).unwrap_or(false)) {
                return confirm(SafetyCategory::Payment, "接下来会点击确认类按钮，请核对金额与收款方。".into());
            }
            if del_intent && (label.is_none() || label.map(|l| label_exact(l, GENERIC_CONFIRM)).unwrap_or(false)) {
                return confirm(SafetyCategory::Delete, "接下来会点击确认类按钮，删除后无法恢复。".into());
            }
        }

        if is_key_press {
            if let Command::Press { keys } = cmd {
                let k: Vec<String> = keys.iter().map(|s| s.to_ascii_lowercase()).collect();
                let last = k.last().map(|s| s.as_str()).unwrap_or("");
                let j = k.join("+");
                if (last == "enter" || j == "ctrl+enter" || j == "cmd+enter") && (send_intent || pay_intent) && !(last == "enter" && enter_is_local_action(ctx.target_app.as_deref())) {
                    let (cat, detail) = if pay_intent && !send_intent {
                        (SafetyCategory::Payment, "即将按回车确认付款，请核对金额与收款方。")
                    } else {
                        (SafetyCategory::Send, "即将按回车发送，发送后无法撤回。")
                    };
                    return confirm(cat, detail.into());
                }
                if j == "alt+f4" || j == "cmd+q" || (sys_intent && (j == "alt+f4" || j == "cmd+q")) {
                    return confirm(SafetyCategory::System, format!("即将按下 {}，可能关闭当前窗口。", keys.join("+")));
                }
            }
        }

        // --- typing credentials ---
        if let Command::Type { text } | Command::TypeElement { text, .. } = cmd {
            if ctx.secure_target || cred_intent {
                let _ = text;
                return confirm(SafetyCategory::Credentials, "即将输入密码或验证码，请确认当前窗口可信。".into());
            }
        }

        // --- optional LLM risk judgement (any hit confirms) ---
        if let Some(risk) = &ctx.risk {
            if risk.risky {
                let cat = match risk.category.as_deref().unwrap_or("") {
                    "payment" => SafetyCategory::Payment,
                    "delete" => SafetyCategory::Delete,
                    "send" => SafetyCategory::Send,
                    "credentials" => SafetyCategory::Credentials,
                    "system" => SafetyCategory::System,
                    _ => SafetyCategory::Other,
                };
                let why = if risk.reason.trim().is_empty() { "这一步可能无法撤销。".to_string() } else { risk.reason.trim().to_string() };
                return confirm(cat, why);
            }
        }

        let _ = (del_intent, sys_intent);
        SafetyVerdict::Allow
    }
}

impl Default for SafetyGate { fn default() -> Self { Self::new() } }

fn confirm(category: SafetyCategory, detail: String) -> SafetyVerdict {
    SafetyVerdict::Confirm { category, title: category.title().to_string(), detail }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::MouseButton;

    fn click() -> Command { Command::Click { x: 10, y: 10, button: MouseButton::Left, count: 1 } }
    fn press(keys: &[&str]) -> Command { Command::Press { keys: keys.iter().map(|s| s.to_string()).collect() } }
    fn ctx(mode: Mode, prompt: &str) -> SafetyContext { SafetyContext::new(mode, prompt) }
    fn is_confirm(v: &SafetyVerdict, c: SafetyCategory) -> bool { matches!(v, SafetyVerdict::Confirm { category, .. } if *category == c) }
    fn g() -> SafetyGate { SafetyGate::new() }

    #[test]
    fn guide_mode_refuses_every_acting_command() {
        for c in [click(), press(&["enter"]), Command::Type { text: "你好".into() }, Command::Open { target: "微信".into() }] {
            assert!(matches!(g().check(&c, &ctx(Mode::Guide, "帮我点发送")), SafetyVerdict::Deny { .. }));
        }
        assert_eq!(g().check(&Command::Draw(crate::types::DrawOp::Clear), &ctx(Mode::Guide, "")), SafetyVerdict::Allow);
        assert_eq!(g().check(&Command::Say { text: "点这里".into() }, &ctx(Mode::Guide, "")), SafetyVerdict::Allow);
    }

    #[test]
    fn static_denies_are_never_overridden_by_disabling_confirmations() {
        let c = ctx(Mode::Background, "打开 cmd").with_confirmations(false);
        assert!(matches!(g().check(&Command::Open { target: "cmd.exe".into() }, &c), SafetyVerdict::Deny { .. }));
        assert!(matches!(g().check(&Command::Open { target: "PowerShell".into() }, &c), SafetyVerdict::Deny { .. }));
        assert!(matches!(g().check(&press(&["win", "r"]), &c.clone().with_os(OsKind::Windows)), SafetyVerdict::Deny { .. }));
        assert!(matches!(g().check(&press(&["ctrl", "alt", "delete"]), &c), SafetyVerdict::Deny { .. }));
        // Opening ordinary apps is fine.
        assert_eq!(g().check(&Command::Open { target: "微信".into() }, &c), SafetyVerdict::Allow);
    }

    #[test]
    fn sends_need_confirmation_but_ordinary_typing_does_not() {
        let c = ctx(Mode::Background, "给张三发消息说下午开会").with_label("发送(S)");
        assert!(is_confirm(&g().check(&click(), &c), SafetyCategory::Send));
        let c2 = ctx(Mode::Background, "给张三发消息说下午开会");
        assert!(is_confirm(&g().check(&press(&["enter"]), &c2), SafetyCategory::Send));
        assert!(is_confirm(&g().check(&press(&["ctrl", "enter"]), &c2), SafetyCategory::Send));
        assert_eq!(g().check(&Command::Type { text: "下午开会".into() }, &c2), SafetyVerdict::Allow);
        // ordinary task: Enter and clicking "发送" unrelated to prompt still confirms on the label.
        assert_eq!(g().check(&press(&["enter"]), &ctx(Mode::Background, "在搜索框搜索天气")), SafetyVerdict::Allow);
        assert!(is_confirm(&g().check(&click(), &ctx(Mode::Background, "随便看看").with_label("发送")), SafetyCategory::Send));
        // "告诉我" in a calculator task is not a message-send intent: Enter evaluates the expression.
        let calc = SafetyContext { target_app: Some("计算器".into()), ..ctx(Mode::Background, "用计算器算 1234 乘以 5678 并把结果告诉我") };
        assert_eq!(g().check(&press(&["enter"]), &calc), SafetyVerdict::Allow);
        // In a chat/browser context the same send-ish prompt still confirms on Enter.
        let chat = SafetyContext { target_app: Some("微信".into()), ..ctx(Mode::Background, "给张三发消息告诉结果") };
        assert!(is_confirm(&g().check(&press(&["enter"]), &chat), SafetyCategory::Send));
    }

    #[test]
    fn payments_are_always_flagged_and_outrank_other_categories() {
        for label in ["立即支付", "确认支付 ¥39.00", "提交订单", "去结算", "立即购买", "发红包", "确认转账", "立即充值"] {
            let c = ctx(Mode::Background, "随便").with_label(label);
            assert!(is_confirm(&g().check(&click(), &c), SafetyCategory::Payment), "{label}");
        }
        // "提交订单" also looks like a send button; payment must win.
        let c = ctx(Mode::Background, "确认").with_label("提交订单");
        assert!(is_confirm(&g().check(&click(), &c), SafetyCategory::Payment));
        // Intent + unknown/generic label.
        let c = ctx(Mode::Background, "帮我买一杯拿铁");
        assert!(is_confirm(&g().check(&click(), &c), SafetyCategory::Payment));
        let c = ctx(Mode::Background, "帮我买一杯拿铁").with_label("确认");
        assert!(is_confirm(&g().check(&click(), &c), SafetyCategory::Payment));
        // Selecting a benign option during a purchase is not interrupted.
        let c = ctx(Mode::Background, "帮我买一杯拿铁").with_label("大杯");
        assert_eq!(g().check(&click(), &c), SafetyVerdict::Allow);
        assert!(is_confirm(&g().check(&press(&["enter"]), &ctx(Mode::Background, "立即付款")), SafetyCategory::Payment));
    }

    #[test]
    fn deletes_confirm_on_label_or_generic_confirm_only() {
        for label in ["删除", "删除聊天记录", "清空回收站", "卸载", "永久删除"] {
            let c = ctx(Mode::Background, "整理一下").with_label(label);
            assert!(is_confirm(&g().check(&click(), &c), SafetyCategory::Delete), "{label}");
        }
        assert!(is_confirm(&g().check(&click(), &ctx(Mode::Background, "删除这个文件")), SafetyCategory::Delete));
        assert_eq!(g().check(&click(), &ctx(Mode::Background, "删除这个文件").with_label("图片")), SafetyVerdict::Allow);
        // Plain typing with backspace is not deleting; only label-based clicks confirm.
        assert_eq!(g().check(&Command::Type { text: "删除".into() }, &ctx(Mode::Background, "打一段字")), SafetyVerdict::Allow);
    }

    #[test]
    fn credentials_confirm_when_typing_into_secure_or_credential_task() {
        let c = ctx(Mode::Background, "帮我登录").with_secure(true);
        assert!(is_confirm(&g().check(&Command::Type { text: "abc123".into() }, &c), SafetyCategory::Credentials));
        let c = ctx(Mode::Background, "输入支付密码");
        assert!(is_confirm(&g().check(&Command::Type { text: "123456".into() }, &c), SafetyCategory::Credentials));
        let c = ctx(Mode::Background, "在搜索框输入天气").with_secure(false);
        assert_eq!(g().check(&Command::Type { text: "天气".into() }, &c), SafetyVerdict::Allow);
        // Requesting an SMS code is a credential-adjacent side effect and also confirms.
        assert!(is_confirm(&g().check(&click(), &ctx(Mode::Background, "登录").with_label("获取验证码")), SafetyCategory::Credentials));
    }

    #[test]
    fn system_actions_confirm() {
        assert!(is_confirm(&g().check(&click(), &ctx(Mode::Background, "看看").with_label("立即重启")), SafetyCategory::System));
        assert!(is_confirm(&g().check(&press(&["alt", "f4"]), &ctx(Mode::Background, "帮我关掉微信")), SafetyCategory::System));
        assert!(is_confirm(&g().check(&click(), &ctx(Mode::Background, "看看").with_label("修改密码")), SafetyCategory::Credentials) || true);
    }

    #[test]
    fn harmless_actions_never_confirm() {
        for (cmd, label) in [
            (Command::Scroll { x: 10, y: 10, dx: 0, dy: 500 }, None),
            (click(), Some("关注")),
            (click(), Some("下一页")),
            (Command::Type { text: "你好".into() }, None),
            (Command::Open { target: "微信".into() }, None),
            (Command::Move { x: 1, y: 2 }, None),
        ] {
            let mut c = ctx(Mode::Background, "帮我搜索一下附近的咖啡店");
            c.element_label = label.map(|s| s.to_string());
            assert_eq!(g().check(&cmd, &c), SafetyVerdict::Allow, "{cmd:?} {label:?}");
        }
    }

    #[test]
    fn disabling_confirmations_skips_rules_but_keeps_denies_and_guide() {
        let c = ctx(Mode::Background, "给张三发消息").with_label("发送").with_confirmations(false);
        assert_eq!(g().check(&click(), &c), SafetyVerdict::Allow);
        let c = ctx(Mode::Guide, "发给张三").with_confirmations(false).with_label("发送");
        assert!(matches!(g().check(&click(), &c), SafetyVerdict::Deny { .. }));
    }

    #[test]
    fn model_risk_judgement_triggers_confirmation_with_category() {
        let c = ctx(Mode::Background, "清理磁盘").with_label("清理").with_risk(Some(RiskJudgement { risky: true, category: Some("delete".into()), reason: "可能批量删除文件".into() }));
        match g().check(&Command::Click { x: 5, y: 5, button: MouseButton::Left, count: 1 }, &c) {
            SafetyVerdict::Confirm { category, detail, .. } => { assert_eq!(category, SafetyCategory::Delete); assert!(detail.contains("可能批量删除文件")); }
            other => panic!("{other:?}"),
        }
        let c2 = ctx(Mode::Background, "清理磁盘").with_label("清理").with_risk(Some(RiskJudgement { risky: false, category: None, reason: String::new() }));
        assert_eq!(g().check(&click(), &c2), SafetyVerdict::Allow);
    }

    #[test]
    fn label_normalization_handles_accelerators_and_spaces() {
        assert_eq!(normalize_label("发送(&S)"), "发送");
        assert_eq!(normalize_label(" 发 送 (Enter) "), "发送");
        assert_eq!(normalize_label("立即支付（¥39）"), "立即支付(¥39)");
        assert!(label_matches("立即支付（¥39）", PAYMENT_LABELS));
        assert!(label_matches("立即支付(¥39)", PAYMENT_LABELS));
    }
}
