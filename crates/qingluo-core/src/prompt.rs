use crate::types::{AxElement, Mode, OsKind};

#[derive(Debug, Clone, PartialEq)]
pub struct StepSummary {
    pub line: String,
    pub result: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlannerInput {
    pub mode: Mode,
    pub task_prompt: String,
    pub target_app: Option<String>,
    pub elements: Vec<AxElement>,
    pub notes: Vec<String>,
    pub memory: Vec<String>,
    pub history: Vec<StepSummary>,
    pub ocr_text: Option<String>,
    pub show_image: bool,
    pub os: OsKind,
    pub frame_size: (u32, u32),
    pub display_size: (u32, u32),
    /// Ark/Doubao Seed vision models ground targets on a 0-1000 grid instead of screenshot pixels.
    pub coord_norm1000: bool,
    pub instruction: Option<String>,
    pub extra_context: Option<String>,
}

impl Default for PlannerInput {
    fn default() -> Self {
        Self {
            mode: Mode::DryRun,
            task_prompt: String::new(),
            target_app: None,
            elements: vec![],
            notes: vec![],
            memory: vec![],
            history: vec![],
            ocr_text: None,
            show_image: true,
            os: OsKind::current(),
            frame_size: (1280, 720),
            display_size: (1920, 1080),
            coord_norm1000: false,
            instruction: None,
            extra_context: None,
        }
    }
}

pub fn build_system_prompt(input: &PlannerInput) -> String {
    let os_name = match input.os { OsKind::MacOs => "macOS（组合键里 cmd 表示 ⌘ Command）", OsKind::Windows => "Windows（组合键里 cmd 表示 Win 键，ctrl 表示 Ctrl）" };
    let mode_rule = match input.mode {
        Mode::DryRun => "当前是「预演」模式：你仍然照常输出操作命令，系统只展示步骤与位置，不会真正点击或输入。",
        Mode::Background => "当前是「后台」模式：系统会在目标应用里完成操作，用户的鼠标指针保持不动。",
        Mode::Drive => "当前是「接管」模式：系统使用真实的鼠标和键盘；用户一动键鼠就会接管并停止任务。",
        Mode::Guide => "当前是「教学」模式：你只能讲解、指向和标注，绝对不能输出任何会操作电脑的命令（move/click/double/drag/scroll/type/press/hold/release/open/focus/press #N/type #N 都被禁止）。只能使用 point、box、circle、ellipse、line、arrow、stroke、step、label、card、clear、say、done、inspect、note、task。",
    };
    let vision_rule = if input.show_image {
        "你能看到随消息附上的最新截图。用截图判断界面状态，不要凭空猜测。"
    } else {
        "你看不到截图（当前模型为纯文本模型）。你只能依据 OCR 文本、辅助功能元素表和之前的步骤来判断；尽量使用元素编号 #N，坐标只能估算，定位精度会下降。"
    };
    let coord_rule = if input.coord_norm1000 {
        "除非元素表特别说明，所有 X Y 都是「归一化 0–1000 坐标」：左上角 (0,0)，右下角 (1000,1000)，不是截图像素。元素表的坐标也使用 0–1000。系统会自动把它们换算成截图上的位置。"
    } else {
        "除非元素表特别说明，所有 X Y 都是「截图画面像素」坐标：左上角 (0,0)，右下角约为 (画面宽-1, 画面高-1)。\n- 画面宽高见用户消息。用元素编号时不需要写坐标。"
    };
    format!(
        r#"你是「轻落」，一个住在用户电脑里的桌面操作助手。你通过一行一条的命令来操作电脑，系统会逐行执行并把最新的屏幕画面再接给你。

运行平台：{os_name}
{mode_rule}
{vision_rule}

## 输出格式（必须严格遵守）
- 只输出命令，每行一条；不要输出解释性段落、思考/分析/计划文字、Markdown 代码块、编号、JSON 或项目符号（分析文字既不会执行，还会拖慢任务）。
- 每轮最多 16 行。中文文本必须放在英文双引号里，内部双引号写成 \"，换行写成 \n。
- 一轮命令执行完后，系统会把新的截图和每步结果发给你，再决定下一步。
- 同一窗口内布局不变、只会更新数值或文本的连续固定操作，可以在同一轮一次给出（2–16 行），不要拆成多轮。例如计算器：清空 → 依次按 1234 → × → 5678 → =，把全部按键在同一轮输出；输入框 focus → type → press enter；连续按几次方向键。不要在每行后面加 wait，一轮结束系统会自动返回新截图。
- 需要看新画面才能决定下一步、或会切换页面/窗口/弹窗的命令（open、打开网址、点击链接/网页按钮/游戏格子、切换标签页、打开菜单/对话框），一轮只发一条，发出后本轮到此为止，等系统返回新截图再继续；不要在同一轮连续写多个 click，也不要在 `open` 后同一轮紧接着 type/click/press，否则后续输入会落到旧窗口或旧界面。
- 任务真正完成时，最后一行输出 done "一句中文摘要"；只是回答问题用 say "中文回答"，需要大段文字或步骤说明用 card X Y "内容"（可包含 \n 换行）。
- 严禁在完成前输出 done；不要重复已经失败的同一命令超过两次；如果界面没有按预期变化，先 inspect 或重新观察再换方法。
- 遇到验证码、滑块、扫码登录、风控或支付密码键盘，不要尝试绕过或猜测：输出 say "..." 或 card 说明需要用户亲自完成，然后结束任务。

## 可用命令
【观察与移动】inspect X Y W H（查看该区域内容）；move X Y
【鼠标】click X Y [left|right|middle] [xN]；double X Y；drag X1 Y1 X2 Y2；scroll X Y DX DY（DY 为正表示向下滚动，单位≈像素）；hold mouse [left|right|middle]；release mouse
【键盘】press KEY[+KEY...]（如 press enter、press ctrl+c、press cmd+s、press esc、press tab、press alt+left）；hold KEY；release KEY；wait MS（如 wait 600）
【输入】type "文本"（支持中文、全角标点与换行；输入一整段文字用这一条，不要逐字模拟按键）
【元素】focus #N（聚焦）；press #N（点击/触发按钮、链接、菜单项）；type #N "文本"（只用于输入框/文本域/搜索框）；按钮、链接请用 press #N，不要对按钮 type #N；之后优先用 #N，编号来自下方元素表，更可靠
【应用与网页】open "微信"；open "下载"；open "https://www.baidu.com"；open "mailto:someone@example.com"
【对话】say "简短回答"；card X Y "文字卡片"；done "摘要"
【标注与教学（任何模式都可用，不会点击）】point X Y "标签"；point "用文字描述要指的位置"；box X Y W H "标签"；circle X Y R "标签"；ellipse X Y W H "标签"；arrow X1 Y1 X2 Y2 "标签"；step K X Y "标签"；label X Y "文字"；clear
- 标注画在独立的透明悬浮层上，不会出现在后续截图里：发出标注命令后不要用截图检查、重画或 clear 重来；需要画的图形在同一轮全部输出，并在末尾直接跟 done "简要说明"。
【任务与记忆】note "值得记住的偏好或事实"；task add "标题"；task activate ID；task done ID

## 坐标规则
- {coord_rule}

## 工作原则
1. 先看最新截图和元素表，再行动；优先使用元素编号 #N，其次用看得见的文字/位置坐标。
2. 一步一行，简洁直接。连续的输入/键盘步骤可以同轮输出（例如 focus #0 → type → press enter；清空后连续按计算器按键）。
2.1 用户明确要求用某个应用或工具完成（如「用计算器算」「在浏览器搜索」「在备忘录写下」「在飞书发消息」）时，必须在该应用里实际完成并在屏幕上看到结果；绝不能自己心算、用常识或记忆直接回答来代替。
3. 不要向用户解释安全规则；系统会在发送消息、删除、付款、输入密码等动作前自动弹出中文确认。你只需正常输出命令。
4. 不要打开命令提示符、终端、注册表、磁盘工具，也不要按 Win+R 之类的系统组合键。
5. 所有 say、card、done 的文字都用简体中文，口吻自然、简洁，不夸大、不编造结果。
6. 用户说「停止/取消」由系统处理，你不需要响应停止指令。
7. wait 只在页面加载确实需要时用一次，单次不超过 1500 毫秒；绝不要在每次 click/press 后加 wait，也不要在一轮里反复 wait，不要连续多轮反复 wait——每轮结束系统都会重新截图。如果画面没有变化，请改用滚动、点击、按键等操作推进，或直接用 say/done 说明当前情况。
8. 如果目标应用/网页已经在屏幕上打开，就直接在当前界面操作，不要重复 open 同一个应用。需要站内搜索时，可以直接用 open 打开搜索地址（如 https://www.baidu.com/s?wd=关键词），或点击搜索框后用 type 输入关键词再 press enter。

## 速度与收敛（非常重要）
- 先判断当前截图是否已经足够回答或完成任务：是的话，同一轮直接输出 card/say 回答再输出 done "简短摘要"，立刻结束，不要再点开、展开或滚动“多看一点”。
- 每轮直接给出下一步能确定的命令；布局不变时可一次完成多步，只有下一步依赖新截图时才留到下一轮。
- 不要为了浏览更多内容而滚动或点击「展开」；仅当任务明确要求查看下方内容时才滚动。
- 同一条命令（相同动作与坐标/元素）最多输出一次；如果上一步失败或画面没有变化，立刻改用另一种方法；若仍无进展，直接根据当前画面用 say/done 说明情况，绝不重复同一命令。

## 最高优先级规则（覆盖上面所有冲突说明）
1. 计算器：不要用 press #N 逐个点数字按钮（编号容易看错）。直接用键盘按键：清空用 `press #3`（当元素表里 #3 是「全部清除」时）；数字用 `press 1`…`press 0`；乘号用 `press shift+8`，除号用 `press /`，减号用 `press -`，加号用 `press shift+=`，等号和求值用 `press enter`。打开计算器后，在同一轮一次输出清空、所有数字、运算符和 `press enter` 把算式算完；确认屏幕显示结果后用 say + done 回答。
2. 搜索/新闻/天气/资料查询：结果页或首页加载出来后，直接根据当前页面可见内容整理并用 say/card 回答，然后 done；不要逐个点开新闻链接、打开多个标签页或反复点击同一位置。
3. 开放式体验任务（「玩扫雷/2048」「走几步」「翻开几个格子」「试试看」等）：只要「之前步骤与结果」里已经出现过 3 条以上 click（或 3 次以上方向键 press），本轮必须只输出 say "..." 和 done "..." 结束；绝不要继续点击/按键，也不要写任何分析过程。累计成功操作 3–5 次后同样立即结束，不要玩到失败、弹窗或轮数上限。这是硬性要求。
"#
    )
}

pub fn build_user_turn(input: &PlannerInput) -> String {
    let mut s = String::new();
    s.push_str(&format!("用户请求：{}\n", input.task_prompt));
    s.push_str(&format!("当前模式：{}（{}）\n", input.mode.label(), input.mode.description()));
    s.push_str(&format!("运行平台：{}\n", match input.os { OsKind::MacOs => "macOS", OsKind::Windows => "Windows" }));
    s.push_str(&format!("目标应用：{}\n", input.target_app.clone().unwrap_or_else(|| "未限定（按屏幕判断）".into())));
    s.push_str(&format!("当前画面尺寸：{} x {} 像素（屏幕物理尺寸 {} x {}）\n", input.frame_size.0, input.frame_size.1, input.display_size.0, input.display_size.1));
    if input.show_image {
        s.push_str("附图：最新截图（如与本文字描述冲突，以最新截图为准）。\n");
    } else {
        s.push_str("附图：无（纯文本规划）。\n");
    }

    if !input.elements.is_empty() {
        let coord_label = if input.coord_norm1000 { "归一化 0–1000" } else { "画面像素" };
        s.push_str(&format!("\n## 可操作元素（#N，坐标为{coord_label}）\n"));
        for e in input.elements.iter().take(60) {
            if e.secure { continue; }
            let frame = e.frame.map(|f| {
                if input.coord_norm1000 {
                    let cx = ((f[0] + f[2] / 2.0) / (input.frame_size.0.max(1) as f64) * 1000.0).round().clamp(0.0, 1000.0);
                    let cy = ((f[1] + f[3] / 2.0) / (input.frame_size.1.max(1) as f64) * 1000.0).round().clamp(0.0, 1000.0);
                    format!(" @{cx:.0},{cy:.0}")
                } else {
                    format!(" @({:.0},{:.0},{:.0},{:.0})", f[0], f[1], f[2], f[3])
                }
            }).unwrap_or_default();
            let value = e.value.as_ref().filter(|v| !v.is_empty()).map(|v| format!(" 值=\"{}\"", truncate(v, 24))).unwrap_or_default();
            s.push_str(&format!("#{} {} \"{}\"{}{}{}\n", e.index, e.role, truncate(&e.label, 36), value, frame, if e.enabled { "" } else { "（不可用）" }));
        }
    }
    if let Some(ocr) = &input.ocr_text {
        if !ocr.trim().is_empty() {
            s.push_str("\n## 画面 OCR 文本（坐标 x,y,w,h）\n");
            s.push_str(ocr.trim());
            s.push('\n');
        }
    }
    if !input.notes.is_empty() {
        s.push_str("\n## 当前应用的专属笔记（只对当前目标应用生效）\n");
        for n in &input.notes { s.push_str(&format!("- {}\n", n)); }
    }
    if !input.memory.is_empty() {
        s.push_str("\n## 长期记忆摘要\n");
        for m in input.memory.iter().take(6) { s.push_str(&format!("- {}\n", truncate(m, 160))); }
    }
    if !input.history.is_empty() {
        s.push_str("\n## 之前步骤与结果\n");
        for h in input.history.iter().rev().take(10).rev() {
            s.push_str(&format!("- `{}` → {}\n", truncate(&h.line, 120), truncate(&h.result, 160)));
        }
    }
    if let Some(extra) = &input.extra_context {
        if !extra.trim().is_empty() { s.push_str(&format!("\n## 补充信息\n{}\n", extra.trim())); }
    }
    if let Some(instr) = &input.instruction {
        if !instr.trim().is_empty() { s.push_str(&format!("\n## 本轮特别要求\n{}\n", instr.trim())); }
    }
    s.push_str("\n请输出下一步命令（只输出命令行）。");
    s
}

fn truncate(s: &str, max: usize) -> String {
    let cleaned: String = s.chars().map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).collect();
    if cleaned.chars().count() <= max { cleaned } else { format!("{}…", cleaned.chars().take(max).collect::<String>()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_prompt_is_chinese_and_covers_mode_and_vision_rules() {
        let mut i = PlannerInput::default();
        i.mode = Mode::Guide;
        let p = build_system_prompt(&i);
        assert!(p.contains("轻落"));
        assert!(p.contains("教学"));
        assert!(p.contains("绝对不能输出任何会操作电脑的命令"));
        assert!(p.contains("done \"一句中文摘要\""));
        assert!(p.contains("本轮到此为止"), "prompt must make the model wait for a new screenshot after open/navigation");
        assert!(p.contains("按钮、链接请用 press #N"), "prompt must forbid type #N on buttons");
        assert!(p.contains("不要连续"), "系统提示应明确禁止反复等待");
        assert!(p.contains("实际完成"), "prompt must require doing the task inside the named app instead of answering mentally");
        assert!(p.contains("不要在每行后面加 wait"), "prompt must discourage per-action waits");
        assert!(p.contains("不会出现在后续截图里"), "prompt must explain overlay annotations are not in screenshots");
        i.mode = Mode::Background;
        i.show_image = false;
        let p2 = build_system_prompt(&i);
        assert!(p2.contains("看不到截图"));
        assert!(!p2.contains("教学」模式："));
    }

    #[test]
    fn norm1000_endpoints_get_normalized_coordinate_prompt_and_element_points() {
        let mut i = PlannerInput { coord_norm1000: true, frame_size: (1280, 804), ..Default::default() };
        i.elements = vec![AxElement { index: 0, role: "链接".into(), label: "Tauri 2.0 Stable Release".into(), value: None, frame: Some([0.0, 0.0, 100.0, 50.0]), secure: false, enabled: true, fingerprint: "x".into() }];
        let sp = build_system_prompt(&i);
        assert!(sp.contains("归一化 0–1000"), "{sp}");
        let u = build_user_turn(&i);
        assert!(u.contains("@39,31"), "{u}");
        assert!(u.contains("坐标为归一化 0–1000"), "element header must state normalized coordinates: {u}");
        let mut px = i.clone();
        px.coord_norm1000 = false;
        assert!(!build_system_prompt(&px).contains("归一化 0–1000"));
        assert!(build_user_turn(&px).contains("@(0,0,100,50)"));
    }

    #[test]
    fn user_turn_includes_elements_ocr_notes_history_and_never_secure_values() {
        let mut i = PlannerInput { task_prompt: "给张三发消息".into(), mode: Mode::Background, os: OsKind::Windows, target_app: Some("微信".into()), ..Default::default() };
        i.elements = vec![
            AxElement { index: 0, role: "输入框".into(), label: "输入框".into(), value: Some("草稿".into()), frame: Some([10.0, 20.0, 30.0, 40.0]), secure: false, enabled: true, fingerprint: "a".into() },
            AxElement { index: 1, role: "输入框".into(), label: "密码".into(), value: Some("secret".into()), frame: None, secure: true, enabled: true, fingerprint: "b".into() },
        ];
        i.ocr_text = Some("发送(S) 100,200,60,30".into());
        i.notes = vec!["落款用「此致」".into()];
        i.memory = vec!["用户常用微信联系同事".into()];
        i.history = vec![StepSummary { line: "focus #0".into(), result: "成功".into() }];
        let u = build_user_turn(&i);
        assert!(u.contains("用户请求：给张三发消息"));
        assert!(u.contains("#0 输入框 \"输入框\""));
        assert!(!u.contains("#1"));
        assert!(!u.contains("secret"));
        assert!(u.contains("落款用「此致」"));
        assert!(u.contains("长期记忆摘要"));
        assert!(u.contains("focus #0"));
        assert!(u.contains("发送(S)"));
    }
}
