# 轻落（Qingluo）设计文档

日期：2026-12-16
状态：待用户确认
参考产品：https://github.com/walidboulanouar/freefall （MIT）

## 1. 意图

为中国本土用户做一款常驻桌面的「语音 + 屏幕」电脑操作 Agent：说一句话，或者输入一句话，它看着屏幕、在你的应用里把事做完；也可以只教学不操作。交互与能力对标 Freefall，但模型、语音、应用、指令、安全确认、合规与分发全部换成中国用户日常真正在用的东西。

为什么是现在：Freefall 证明了这条产品路线（连续屏幕流 + 流式逐行执行 + 快速决策 + 安全闸门 + 悬浮伙伴）在真实桌面上可用，但它是 macOS 优先、默认依赖 OpenAI/Gemini/OpenRouter、快捷键与中文输入法冲突、对国产自绘应用（微信、钉钉、飞书、WPS 等）的辅助功能树依赖过重，也没有中国用户需要的国产模型与语音链路。

目标用户：主要使用 Windows 10/11 或 macOS 13+ 的中国办公人群、学生、内容创作者与效率工具爱好者。机器上同时装有微信、QQ、钉钉、飞书、WPS、浏览器与国内影音/购物应用；不一定有海外账号或信用卡；对「AI 会替我在微信里发消息、点支付」高度敏感，需要看得见、停得下、说得清数据去了哪。

## 2. 目标与非目标

### 目标
- 功能上覆盖 Freefall README 与 macOS 应用列出的全部能力（见第 4 节映射表），**全部实现**，不含「占位按钮」。
- 平台：macOS（Apple Silicon + Intel，macOS 13+）与 Windows（Windows 10 1903+ / Windows 11，x64）。同一套 Rust 内核与前端代码。
- 技术：Tauri 2 桌面壳 + React/TypeScript 前端 + Rust 内核 + 平台原生适配层。视觉遵循 Google Material 3（Material You）：动态取色、大圆角、胶囊按钮、Navigation Rail、亮暗主题、中文排版优化。
- 首次运行不依赖任何被墙服务：无 Key 可离线 Demo；国产模型服务商是一等公民；海外服务收进「海外服务（数据出境）」分组。
- 三端一致的安全语义：预演（dry-run）默认、后台模式默认、教学永不操作、Esc×2 必停、发送/删除/支付/密码前确认、密码框永不读取、无遥测、数据本地保存可导出删除。

### 非目标
- 不做 Linux、移动端、HarmonyOS。
- 不做绕过验证码/滑块/风控的自动化；遇到验证交给用户。
- 不自建模型 API 中转或账号计费系统；用户使用自己的服务商 Key。
- 不做代码签名/公证（没有证书）；提供可复现的打包脚本与未签名安装包说明。
- 不承诺与上游二进制协议兼容；借鉴其协议概念与 MIT 代码，不维护与上游的 wire 兼容。

### 反目标（即使功能「齐了」也算失败）
- 为了快而把中文输入变成逐键模拟，导致拼音输入法把文本打乱。
- 快捷键与中文输入法切换冲突，或安装后抢焦点、挡不住地浮在最上层。
- 启动流程要求用户先注册我们的账号，或先配置海外服务。
- 安全确认只靠关键词，把「给张三发消息」放过去；或者每个动作都弹窗，让人直接关掉确认。

## 3. 约束

- 本机开发环境：macOS（Darwin 25.6，arm64），Node 22、pnpm 10、Rust 1.96、Tauri CLI 2.13、Python 3.11。Windows 代码在本机只能做交叉 `cargo check`，真机行为由用户在 Windows 上验证。
- 没有 Apple Developer ID 与 Windows EV 证书；Tauri 打包产出未签名 `.app`/`.dmg` 与 `.msi`/NSIS。
- 国产模型绝大多数提供 OpenAI 兼容的 Chat Completions（含流式、视觉、模型列表），少数（实时语音、部分 ASR/TTS）是自有协议；适配层必须允许自定义 base URL、模型名、额外请求头。
- 中文输入法（微软拼音、搜狗、微信输入法、macOS 拼音）会拦截逐键事件，输入文本必须走剪贴板粘贴或无障碍插入，并在之后恢复剪贴板。
- 国产桌面应用大量为 Electron/CEF 或自绘控件，Windows UIA / macOS AX 树不完整或缺失；必须保留视觉 + OCR 兜底路径。
- 上游是 MIT 许可，可借鉴代码；需在 NOTICE 中保留版权与许可声明。

## 4. 中国化映射（功能对账表）

「上游能力」列来自 Freefall README、protocol schema、Swift 应用与 Rust clients 的逐项盘点。实现时此表转为验收清单。

| # | 上游 Freefall 能力 | 轻落对应实现 | 说明 |
|---|---|---|---|
| 1 | 菜单栏 popover：提问、模式切换、当前任务步骤、停止 | 系统托盘 + 全局快捷键 + Material 3 主窗口；快捷面板作为主窗口「首页」紧凑视图 | Windows 无菜单栏，用托盘 + 主窗口 |
| 2 | 按住 `⌃Space` 说话 | 默认 `Alt+Space`，支持「按住说话」「按一下说」；可录制修改；拒绝已被系统占用的组合 | `Ctrl+Space` 在 Windows/macOS 都是中文输入法切换 |
| 3 | 屏幕伴飞伙伴（7 状态：待命/聆听/思考/执行/暂停/出错/完成） | 「小落」透明置顶悬浮层，状态与上游一致，中文文案 | 跟随光标、点击穿透、不进截图（可配） |
| 4 | 四种模式 Dry-run/Background/Drive/Guide | 预演 / 后台 / 接管 / 教学；后台为默认 | 教学模式在原生执行层直接拒绝一切操作类命令 |
| 5 | 输入两次 Esc 停止 | 全局键盘监听，1 秒内两次 Esc；原生层兜底 | 所有模式生效，不可关闭 |
| 6 | 确认胶囊，倒计时结束不执行 | 中文确认胶囊窗口：动作、原因、倒计时、取消/立即执行 | 场景化分类见 #25 |
| 7 | 任意规划模型：OpenAI、Anthropic、Gemini、OpenRouter、DeepSeek、Ollama、LM Studio、vLLM、OpenAI 兼容、ChatGPT 订阅 | 国产优先（用户确认的全集）：**火山方舟/豆包、阿里云百炼/通义千问、腾讯混元、DeepSeek、智谱 GLM、MiniMax、Kimi**，以及硅基流动、百度千帆等；**自定义（OpenAI 兼容：base URL + 模型 + Key，可加请求头；Ollama/LM Studio/vLLM 同一条路径）**；国产 Coding Plan 快速配置；海外服务折叠区（OpenAI/Anthropic/Gemini/OpenRouter，选中时提示数据出境） | 模型列表从 `GET /models` 动态拉取，失败回退内置列表 |
| 8 | 快决策模型：OpenAI Decisions、Typesafe Jev、Nemotron、结构化输出、离线启发式 | 默认离线启发式；可选「国产轻量模型 JSON 判定」（任一已配模型）；不依赖国外决策 API | 地址判断、完成判断、风险判断、计划过期判断 |
| 9 | 实时模型：Gemini Live、OpenAI Realtime（Qwen Omni 上游为实验） | Live 模式：通义 Qwen-Omni Realtime 一等公民；通用 OpenAI Realtime 兼容端点（可填豆包等兼容网关）；无可用配置时引导到按住说话 | Live 与本地语音互斥（本地 STT 开启时禁用 Live） |
| 10 | 屏幕采集：连续、变化才发、降采样、时间戳、多屏、排除自身 | 同左；macOS 用 ScreenCaptureKit（xcap），Windows 用 Windows Graphics Capture（xcap）；整屏/私有单应用；采集时临时隐藏自身悬浮层 | 私有模式只采目标窗口，失败即停（fail closed） |
| 11 | 辅助功能树与 `#N` 编号、操作前校验 | macOS AX / Windows UIA 读取绑定目标；`#N` 元素命令；操作前重新校验元素指纹 | 读不到时自动降级视觉，不报错阻塞 |
| 12 | 本地/云端语音识别与语言设置 | 默认中文（zh-CN，自动识别中英混说）；OpenAI 兼容转写接口（硅基流动 SenseVoice/FunAudio、OpenAI 等）；本机离线：sherpa-onnx 跑 SenseVoice-Small/Paraformer（ModelScope 下载）；第三方本机 whisper-server（127.0.0.1）；热词表补应用名 | 按住说话为主；点按模式用静音检测自动结束 |
| 13 | 语音播报（默认关，本机/OpenAI 音色） | 默认关；本机音色（macOS `say` 中文音色 / Windows SAPI 中文音色）；OpenAI 兼容 `/audio/speech`（硅基流动 CosyVoice 等）；语速可调 | 按住说话或 Esc 立即停止播报 |
| 14 | 流式逐行命令，每行完成即执行 | 同左：SSE 流式解析，一行完整即进安全闸门与执行队列；命令串行执行；每轮后取新帧再规划 | 命令语法见 #16 |
| 15 | 命令语法：move/click/double/drag/scroll/type/press/hold/release/wait/mouse/inspect/say/done/task/note/point/press #N/type #N/focus #N/open/draw | 完整保留（英文规范命令，模型输出稳定）；`type` 中文走剪贴板/无障碍；`open` 支持应用别名、文件夹、URL、mailto；draw 支持 box/circle/ellipse/line/arrow/stroke/step/label/card/clear | 解析器与安全性单测覆盖 |
| 16 | 英文瞬发指令（无模型）：scroll/next tab/zoom/press/click/type/open/again | 中文瞬发：往下滚/滚到底/翻页/上一页/下一个标签页/放大缩小/按Ctrl+C/点这里/双击/右键/输入"…"/打开微信/打开下载文件夹/打开B站/百度搜索xx/再来一次/多一点/少一点；支持中文数字；15 秒内有效 | 不经模型，毫秒级，走同一安全闸门 |
| 17 | 应用/站点打开：Safari、Downloads、mailto、URL | 中国应用库：微信、QQ、钉钉、飞书、企业微信、WPS、高德/百度地图、淘宝、京东、拼多多、B站、抖音、小红书、网易云音乐、QQ音乐、百度网盘、夸克、12306、滴滴、美团、支付宝、系统计算器/记事本/画图/设置（Windows）与对应 macOS 应用；站点搜索：百度、必应中国、B站、知乎、微博、豆瓣、淘宝、京东、小红书；`mailto:` 打开默认邮件或 QQ/网易邮箱网页 | 别名表 + 可执行文件/包名 + macOS bundle id；找不到时报中文可操作提示 |
| 18 | 后台模式：AX 按、聚焦、插入，键盘事件只投给目标应用；替换前校验全选；指针不动 | Windows：UIA Pattern + 目标窗口消息/输入；macOS：AX API + `CGEventPostToPid`；AX 不可用时用目标窗口坐标投递 | 在后台模式中用户可继续操作其他应用 |
| 19 | 接管模式：真实鼠标键盘，用户动键鼠即接管 | 同左；需设置里显式允许；按住键与鼠标在中断时释放 | 预演/接管模式中用户输入中断规划 |
| 20 | 教学（Guide）：只讲解、指向、画框/圈/箭头/编号/答案卡，绝不操作 | 同左；原生执行层拒绝全部操作命令；绘制不遮挡密码框；一次 Esc 清空绘制 | 答案卡中文排版 |
| 21 | 例程：私有模式成功任务可存为例程、审核后运行、`run <name>` | 任务完成后「存为例程」；审核界面可改名、启停、删步；「运行例程 XX」瞬发匹配；可回放的步骤（按元素名点击/按角色输入/按键）由本地执行，其余交回规划模型续跑；拒绝/停止/不确定即结束 | 例程不含坐标、字段值、原始输入命令 |
| 22 | App 笔记：每应用最多 5 条、10 个应用，仅目标/前台应用时发送 | 同左，中文示例（如「给邮件署名：此致，张三」）；SQLite 存储 | 设置内管理；可全局关闭 |
| 23 | 记忆：本机 `memory.json`，摘要随请求发送 | 同左，本机 SQLite/JSON，可查看、删除、关闭 | 不保存密码、支付信息 |
| 24 | 安全闸门：规则、风险判断、确认；发送/删除/支付/密码确认；可整体关闭 | 分层：静态拒绝规则 → 场景规则（消息发送、删除、下单/支付/转账/红包、凭据、系统电源/安全设置）→ 可选模型风险判定 → 确认胶囊。支持整体关闭确认，但 Esc×2 与教学不操作不可关闭 | 规则同时覆盖中文与英文关键词 + 任务意图上下文 |
| 25 | 安全场景（英文语义） | 场景化中文：发微信/QQ/钉钉/飞书/邮件/短信；删除聊天记录/文件/回收站；支付宝/微信支付/下单/付款/转账/红包（单独高亮）；输入或修改密码/验证码；修改系统安全设置 | 倒计时默认 30 秒，超时不执行 |
| 26 | 密码与安全输入框永不读取、不绘制 | 同左：平台层识别 secure field，AX/UIA 不返回其值，绘制避开，OCR 结果落入密码框附近不自动使用 | 双端各自实现并有单测/手工验收 |
| 27 | 整屏 vs 私有模式（绑定进程 pid + 启动时间，失败即停） | 同左；前台应用名只暴露目标应用；私有模式不允许回退整屏 | |
| 28 | MCP server（stdio、本地 HTTP + Bearer Token），工具 observe/run_task/task_status/tasks/act/decide/point/stop/set_mode | 同左；`qingluo mcp` 通过本机回环控制端口代理到运行中的应用；另附 Trae、通义灵码、CodeBuddy、Qoder、Claude Code、Codex、Cursor 配置示例 | HTTP 仅绑定 127.0.0.1 |
| 29 | 本机 Brain 服务（WebSocket 会话协议） | 应用内置本机控制服务（127.0.0.1:8765，可改端口，带本机令牌），JSON-RPC/事件推送；供 CLI、MCP、自动化脚本使用 | 外部客户端可观察、发起任务、查询任务、发命令、停止、切模式 |
| 30 | CLI：run/serve/doctor/models/speech-model/mcp/notes/replay/bench | `qingluo` CLI 复用同一内核：run（默认预演，--live 需确认）、doctor、models、notes、speech-model（下载/删除/列出本机模型）、mcp、replay（计时表）、bench（采集/首字延迟） | 不提供 serve（由桌面应用承担），CLI 的 mcp 可独立以预演模式运行 |
| 31 | 首次披露页、运行中状态标签（屏幕→服务商） | 中文《隐私与数据说明》+ 顶栏状态芯片「屏幕 → 火山方舟（工作中）」/「空闲时不会发送」；选中海外服务时单独的数据出境确认 | 首次使用前同意；设置内可重新查看 |
| 32 | 密钥存 Keychain，只传给大脑进程环境 | 系统凭据库（macOS Keychain / Windows 凭据管理器）；Key 只在 Rust 进程内使用，不写日志、不进前端存储、不回显；错误信息脱敏 | 自测覆盖日志脱敏 |
| 33 | 每日从 GitHub 检查更新 | 国内镜像更新检查（默认配置文件指向可替换 JSON 地址，记录在设置里；不自动下载）；未配置时显示「当前已是最新开发版」 | 不使用 GitHub 作为默认更新源 |
| 34 | 历史、任务步骤与耗时、分享图、计时日志、replay | 历史（SQLite，按日分组、搜索、删除、存为例程）；步骤耗时；一键生成分享卡片图（保存/复制）；本地 JSONL 计时日志 + `qingluo replay` | run 日志目录在应用数据目录下 |
| 35 | 6 步引导：权限、选模型、Key、披露、Demo 试跑 | 中文引导：欢迎 → 权限体检（录屏/辅助功能/输入监控/麦克风，macOS 打开对应系统设置；Windows 说明受保护窗口限制）→ 模型服务（预设 → Key 获取指引 → 粘贴 → 测试连接，或跳过用 Demo）→ 隐私与数据说明同意 → 试跑（离线 Demo + 瞬发指令）→ 完成（快捷键） | 未完成可稍后继续；Demo 无需 Key 与网络 |
| 36 | 设置：通用/语音/模型/安全/快捷键/隐私/关于 | 同七组 + 「主色」选择（蓝/绿/紫/橙，Material You 取色）；关于页含开源许可与上游致谢 | |
| 37 | 字幕/语音地址判断、计划过期、完成判断 | 中文地址判断（叫「小落/轻落」或直接下指令）、完成判断（done 或决策模型）、过期判断（新帧/新输入） | 离线启发式兜底 |
| 38 | 界面语言 | 全中文界面与中文错误提示（含修复建议）；模型提示词与示例中文 | |
| 39 | 不保留的上游特性 | ChatGPT 订阅（Codex CLI）、Gemini Computer Use、Dexter 指针通道、OpenRouter/Vercel 默认、Homebrew/install.sh、Safari/Apple Mail 专属逻辑 | 用国产等价物替代；通用指针定位由 `point "描述"` + OCR/定位模型承担 |
| 40 | 需要保留的通用机制 | 协议化事件、四种模式、预演默认、Esc×2、用户输入接管、无遥测、本地日志、例程、App 笔记、记忆、MCP、CLI、基准计时 | |

### 中国化体验细则（横切）
- 文案：简体中文；金额用 ¥；日期 `YYYY年M月D日`，周一开始；数字与英文之间留空格；错误提示三段式（发生了什么 / 为什么 / 下一步怎么做）。
- 快捷键：默认 `Alt+Space`；录制时拒绝系统保留组合（`Ctrl+Space`、`Win+Space`、`Cmd+Space`、`Cmd+Tab`、`Alt+Tab`、`Ctrl+Shift` 等）并说明原因；支持「按住说话 / 按一下说」。
- 文本输入：`type` 一律使用剪贴板 + 粘贴（后台模式可尝试 AX/UIA 插入），避免输入法干扰；保留换行；粘贴后延迟恢复原剪贴板；不对密码框使用剪贴板。
- OCR：macOS Vision（`VNRecognizeTextRequest`，zh-Hans）与 Windows `Windows.Media.Ocr`（中文语言包，系统已有）；结果用于 `point "描述"`、`find` 工具与视觉规划补充。
- 国产应用适配：微信/QQ/钉钉/飞书等消息类用「聚焦输入框 → 粘贴 → 确认 → 回车」流程；顶部提示目标应用；不自动点击添加好友、授权登录、支付确认等敏感按钮（进入确认类）。
- Live 隐私：私有模式下只捕获并读取选定应用；验证码/密码画面屏蔽。
- 首次无网可用：Demo 模型是脚本化的，不联网也能完成一次预演。

## 5. 方案选择

### 方案 A：Tauri 2 + Rust 单内核（选定）
Tauri 2 壳 + React/TS/MUI 前端；规划、决策、安全、例程、MCP、控制服务都在 Rust 内核中，平台原生能力在 `qingluo-platform` crate。单安装包、无 Python 运行时、三端（本次两端）一套代码；国产模型全部 OpenAI 兼容，Rust 内直接流式调用。代价是上游 Python 大脑中的成熟逻辑（安全闸门、例程、Live）需以 Rust 重写并逐项对照测试。

### 方案 B：Tauri 2 + 复用上游 Python 大脑（Sidecar）
功能对齐最快，但每个平台要打包 CPython 与依赖，安装包大、启动慢；上游大脑 Windows 支持是预览；国产 ASR 与中文瞬发仍要改 Python；技术栈多一层。未选。

### 方案 C：Tauri 2 + 前端 TypeScript 内核
开发最快，但常驻后台、实时语音、密钥边界、MCP 都不适合放在 WebView 内。未选。

### 关键实现选择（我的决定）
- 前端：React 19 + TypeScript + Vite + MUI 7（按 Material 3 令牌深度定制），状态用 Zustand；图标用 `@mui/icons-material`；不加载在线字体，中文用系统字体栈（PingFang SC / Microsoft YaHei UI / HarmonyOS Sans / MiSans / Noto Sans SC）。
- 窗口：主窗口（1080×720，最小 900×620，隐藏标题栏用自绘顶栏）；`overlay` 透明全屏窗口（覆盖光标所在显示器，点击穿透，用于悬浮伙伴与绘制）；`confirm` 独立小窗口（可点击，定位在目标附近）；托盘菜单（打开主窗口/开始说话/暂停/退出）。
- 原生 crate 选型（实现时可替换，但必须双边可编译）：
  - 采集：`xcap`（macOS ScreenCaptureKit / Windows Graphics Capture），JPEG 编码 `image`。
  - 模拟输入：`enigo`（鼠标/键盘/Unicode 文本），剪贴板 `arboard`。
  - 全局输入监听与 Esc×2：`rdev`（macOS 需要辅助功能/输入监控，Windows 低层钩子）。
  - 无障碍：macOS 用 `objc2-*`（AXUIElement、CGEventPostToPid）；Windows 用 `uiautomation` 或 `windows` crate（UIA、WindowFromPoint、PostMessage）。
  - 音频：`cpal` 采集，`hound` 写 WAV，自实现重采样与能量 VAD。
  - 存储：SQLite（`rusqlite` bundled）+ JSON 配置；凭据 `keyring`（macOS Keychain / Windows Credential Manager）。
  - HTTP/SSE/WS：`reqwest`（rustls，支持代理）、`tokio-tungstenite`、`eventsource-stream` 或自解析 SSE。
  - 本机离线语音：优先 `sherpa-onnx`（`sherpa-rs` 预编译库或官方动态库），模型 SenseVoice-Small / Paraformer 从 ModelScope 下载并校验 SHA-256；若该依赖在某平台无法随应用打包，保留「本机 whisper-server（127.0.0.1）」作为同等级的本机方案，并在设置中明确显示当前引擎。此项在计划阶段先做 1 小时技术验证再定。
- 平台抽象：`Platform` trait 拆成 `Capture`、`Accessibility`、`Input`、`Clipboard`、`Ocr`、`System` 六个能力；提供 `MockPlatform`（单测）、`DemoPlatform`（离线演示）、`NativePlatform`（macOS / Windows `cfg` 实现）。所有核心逻辑只依赖 trait。
- 事件总线：内核通过 `tokio::sync::broadcast` 发出 `CoreEvent`（状态、转写、计划增量、命令、步骤、确认、听到/停止、绘制、任务更新、Live 状态）；Tauri 层订阅后转成前端事件并驱动悬浮层；本机控制服务同时对外广播。

## 6. 总体架构

```
┌──────────────────────────── 主窗口 / overlay / confirm（WebView, React + MUI）────────────────────────────┐
│ 首页 · 历史 · 例程 · 设置 · 引导        │ 悬浮伙伴 + 绘制画布 │ 确认胶囊                              │
└───────────────▲──────────────────────────────────────────────────────────────┬──────────────────────────┘
                │ Tauri commands / events                                      │ invoke
┌───────────────┴────────────────────────── Tauri 壳（src-tauri）────────────────┴──────────────────────────┐
│ 托盘 · 全局快捷键 · 窗口管理（定位/穿透） · 权限检查 · 单实例 · 开机自启 · 前端桥                   │
└───────────────▲──────────────────────────────────────────────────────────────┬──────────────────────────┘
                │ CoreEvent                                                     │ CoreHandle（命令）
┌───────────────┴──────────────────────────── 内核 qingluo-core ────────────────┴──────────────────────────┐
│ Orchestrator（会话/任务/模式/停止）  Planner（中文提示词 + SSE 流 + 逐行队列）  Decision（启发式/JSON） │
│ Instant（中文瞬发）  SafetyGate（规则/场景/风险/确认）  Commands（解析）  Executor（命令→平台动作）      │
│ Voice（STT/TTS/VAD/热词）  Live（Realtime + 工具）  Routines  Memory  AppNotes  Grounding（AX+OCR）      │
│ Providers（国产 OpenAI 兼容/预设/模型列表）  Storage（SQLite/JSON）  Secrets（keyring）  Clock（计时）    │
│ ControlServer（127.0.0.1 WebSocket/JSON-RPC）                                                           │
└───────────────▲──────────────────────────────────────────────┬──────────────────────────────────────────┘
                │ Platform trait                                              │
┌───────────────┴──────────────────────────── qingluo-platform ──┴──────────────────────────────────────────┐
│ Capture（xcap） · Input（enigo/剪贴板） · Accessibility（AX / UIA） · Ocr（Vision / WinOCR） · Listeners   │
│ macOS 实现（cfg target_os = "macos"）        │ Windows 实现（cfg target_os = "windows"）                  │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

工作区布局：

```
qingluo/
  Cargo.toml                    # workspace: crates/*, src-tauri
  crates/qingluo-core/          # 内核库（无 Tauri 依赖） + 单测
  crates/qingluo-platform/      # 平台 trait + macOS/Windows/Mock/Demo 实现
  crates/qingluo-cli/           # 二进制 qingluo：run/doctor/models/notes/speech-model/mcp/replay/bench
  src-tauri/                    # Tauri 应用（库 + main）
  src/                          # React 前端（主窗口、overlay、confirm 三个入口，共用设计系统）
  public/
  docs/                         # 设计、计划、验收清单、NOTICE
  scripts/                      # 打包、模型下载、冒烟测试
```

## 7. 核心流程

### 7.1 一次任务（预演/后台/接管/教学）
1. 触发：主窗口输入、全局快捷键（按住/点按）转写完成、例程匹配、MCP `run_task`、瞬发指令。
2. Orchestrator 创建 Task（目标、模式、来源、目标应用、时间），发送 `task.updated`。
3. 瞬时命令优先：`Instant::match` 命中 → 生成命令 → 安全闸门 → 执行 → 结束。未命中进入规划。
4. 规划循环（每轮）：
   - 取新帧（整屏或私有目标窗口；变化门控 + 心跳 2 秒）；若是私有模式，附绑定目标的应用名与 AX/UIA 元素表（`#0..#N`，密码框不列出）。
   - 组装中文系统提示词：角色、可用命令、坐标口径、当前模式、目标应用、元素表、App 笔记、记忆摘要、最近步骤、用户请求。
   - 调规划模型（流式）。解析器按行切分：忽略代码围栏/空行/注释；每解析出一行命令立即入队（带序号），Executor 串行消费：
     - 安全检查（静态拒绝/场景规则/风险判定/确认胶囊）→ 原生执行 → 结果（成功/失败/原因/耗时/observed_via）。
     - 每步开始/结束发事件，前端时间线与悬浮伙伴同步。
   - 一轮命令处理完后（或收到 `done`/`say`/`task`），若任务未结束且未取消：取新帧，进入下一轮，把上一轮命令与结果摘要带入（上限 600 token 左右）。达到 `max_turns`(默认 12)/`max_seconds`(默认 120 秒) 或用户停止则终止。
5. 结束：`done "摘要"` 或超时/停止/错误；写历史与 JSONL 计时日志；若任务由用户发起且成功，在历史详情提供「存为例程」。
6. 停止：`cancel` 信号取消当前 SSE 请求/等待确认/命令队列；已按下的键与鼠标由执行层释放；悬浮伙伴回待命；记录「已停止」。
7. 用户接管：预演/接管模式中全局监听捕获用户键鼠（排除代理注入的标记事件），取消当前任务；后台/教学模式不受影响（Esc×2 仍有效）。

### 7.2 语音（按住说话 / 点按）
- 快捷键按下：开始采集麦克风（16 kHz 单声道），悬浮伙伴进入「聆听」，打开麦克风指示灯；点按模式用能量 VAD 判断说完（800 ms 静音）。
- 说话中：每约 1.2 秒取累计音频调 STT 得到部分转写（若服务商支持；本机引擎更快）→ 发 `transcript.partial`；用地址判断（离线：含「小落/轻落」或像指令；可选决策模型）决定是否在说完前就启动规划；带上次未完成尾部防止重复执行。
- 松开/静音：最后一次完整转写 → 若为空或不像在叫轻落（点按模式且无称呼且非指令）→ 提示未听到请求。
- 文本交 Orchesrator 走 7.1；语音消息显示在首页「最近对话」。
- 播报：若开启，把 `say`/`done`/答案卡文本交给 TTS，播放可被说话键或 Esc 打断。
- 隐私：整屏/私有模式规则同屏幕；本地 STT 开启时音频不出本机，Live 禁用；私有模式下音频仍发送给所选云 STT（设置里逐项说明）。

### 7.3 确认胶囊
- SafetyGate 返回 `Confirm{id, title, detail, category, expires_at}`；Orchestrator 暂停该命令（队列不前进）。
- Tauri 层在目标元素/光标附近打开 `confirm` 窗口（倒计时进度环 + 「取消」「立即执行」；支付/转账用醒目红色图标与「确认支付 ¥xx」类文案）；主窗口同步显示确认卡片。
- 用户点「立即执行」→ 继续；「取消」、超时（默认 30 秒）、Esc×2、用户接管 → 拒绝该命令；拒绝后规划循环带着「用户拒绝」结果继续或结束（若命令是发送/支付，任务结束并说明未执行）。
- 关闭确认（设置）→ 安全闸门跳过确认与风险询问，但静态拒绝、教学不操作、Esc×2 仍在。

### 7.4 例程
- 存：任务完成后从步骤中提炼（步骤动作类型 + 角色/标签/按键 + 是否交回规划器），剔除坐标、字段值、原始输入文本；标题取用户请求。
- 审核：用户可改名、启停、删除、删步；保存到 SQLite。
- 运行：输入/说「运行例程 XX」或例程页点运行；瞬发匹配 → 需要时切换目标应用 → 逐步执行可回放步骤（按元素名/UIA/AX 查找并点击/输入，或按键）；每一步有超时；某步找不到或不可回放 → 把原始请求 + 已完成步骤交回规划器续跑；用户拒绝/停止/Esc/目标应用不存在 → 结束。

### 7.5 Live 模式
- 入口：首页「实时」开关；开启前检查：未启用本地 STT、已配置 Live 服务商、已同意披露。
- 连接：wss（Qwen-Omni Realtime 或用户配置的 OpenAI Realtime 兼容端点）；发送：音频 PCM16 帧（说话时 24 kHz，静默时停）、屏幕帧（变化时最多约 1 帧/秒，私有模式只发目标窗口且屏蔽外部）；接收：转写增量、语音音频（播放）、工具调用。
- 工具：`act`（命令行走同一安全闸门/执行器/模式）、`find`（AX 元素名/描述优先，其次 OCR，再其次定位模型）、`check`（决策模型判断是否完成）、`say`（气泡/答案卡）、`task`（交给常规规划循环做多步任务）。
- 停止：关闭开关/Esc×2/用户接管（按模式）；断线重连 2 次后停止并给出中文原因。

### 7.6 MCP 与控制服务
- 控制服务：应用启动时监听 `127.0.0.1:8765`（端口冲突则 +1 直到可用；令牌保存在本机数据目录，权限 600）。HTTP JSON-RPC（POST /rpc，Bearer Token）+ WebSocket /events 订阅事件；仅回环。
- `qingluo mcp`（stdio，JSON-RPC 2.0 / MCP 2025 协议）：初始化时连接控制服务；若应用未运行，根据 `--standalone` 启动一个仅预演的内核（不注入输入）。工具：`qingluo_observe`、`qingluo_run_task`、`qingluo_task_status`、`qingluo_tasks`、`qingluo_act`、`qingluo_decide`、`qingluo_point`、`qingluo_stop`、`qingluo_set_mode`。`--http 127.0.0.1:8766` 时校验 Bearer。
- 文档给出 Trae / 通义灵码 / CodeBuddy / Qoder / Claude Code / Codex / Cursor 配置片段。

## 8. 数据模型（核心）

- `Task { id, title, prompt, mode, source, target_app, status(Pending|Running|WaitingConfirm|Done|Stopped|Failed), summary, created_at, finished_at, duration_ms }`
- `Step { task_id, idx, kind(Plan|Command|Confirm|Say|Answer|Info), text, detail, status, started_at, duration_ms, observed_via }`
- `Routine { id, name, prompt, target_app, steps_json, enabled, created_at, updated_at }`
- `AppNote { app_key, app_name, content, position }`（≤10 应用 × 5 条）
- `Memory { id, kind, content, created_at }`
- `Setting`（JSON）：theme、seed、autostart、shortcut、talk_style、mode、confirmations、confirm_timeout_s、drive_allowed、pointer_tolerance、privacy(whole|private, private_app)、capture(show_overlay, draw_visible, exclude 自身)、voice(stt_provider/model/key 引用, language, hotwords, tts_enabled/voice/rate)、planner(provider, model, base_url, key_ref, extra_headers)、decider(mode, provider, model)、live(enabled_provider, model, key_ref)、grounder、update_url、onboarding_done、disclosure_accepted_at、app_notes_enabled、memory_enabled。
- 密钥：keyring service `com.qingluo.desktop`，account = provider profile id；设置只存 `key_ref`；环境变量可覆盖（`QINGLUO_<PROVIDER>_API_KEY`）方便 CLI。
- 文件位置：macOS `~/Library/Application Support/com.qingluo.desktop/`，Windows `%APPDATA%\com.qingluo.desktop\`：`qingluo.db`、`config.json`、`logs/runs/<task>.jsonl`、`models/`、`control.token`、`export/`。
- 计时日志事件：`observe`, `dispatch`, `inference_first_token`, `inference_done`, `safety`, `execute`, `feedback`, `turn`；`replay` 打表。

## 9. 安全模型

1. **模式层**：教学模式命令集白名单（只允许 point/circle/ellipse/box/highlight/arrow/line/stroke/step/label/card/clear/say/done/task/note/inspect/wait），原生执行层二次检查；预演模式不调用任何注入/粘贴接口，只返回「将执行」。
2. **命令层静态拒绝**：关系统防护/防火墙/杀毒、提权、格式化/分区、批量删除系统目录、关闭安全确认、访问浏览器密码库、读取凭据文件、`mailto:` 群发、静默安装、执行任意 shell（本产品不提供 shell 命令）；命中即拒绝并说明。
3. **场景确认**：发送消息/邮件/评论、删除、支付/下单/转账/红包、输入凭据、系统安全设置。判定输入：命令文本（`type` 内容、"发送/付款"快捷键如 Enter/Ctrl+Enter 与上下文任务）、点击目标标签（AX/UIA/OCR 文本）、任务意图、可选决策模型的风险判定（JSON `{risky, category, reason}`）。支付/转账类最高优先级，模型判定与规则任一命中即确认。
4. **确认**：见 7.3；记录决定到步骤与审计日志。
5. **隐私**：整屏/私有；私有绑定 pid+启动时间，校验窗口归属，失配即停；AX/UIA 只读绑定目标；密码框不读值；日志与错误脱敏（Key、Bearer、cookie 样式串、身份证/银行卡号样式串）；不上传遥测；导出/删除全部数据。
6. **输入安全**：驱动注入事件带标记（macOS 事件 source userData / Windows 发送队列标记），避免被当作用户接管误判；中断时释放所有按键与鼠标；粘贴前保存剪贴板并在 300 ms 后恢复（若用户期间改过剪贴板则不覆盖）。
7. **控制面**：仅回环；令牌校验；MCP HTTP 同样；`act` 与会话内命令走同一闸门；无 UI 的 CLI 拒绝确认请求（等同拒绝）。
8. **更新**：只提示不自动装；清单含版本、平台、URL、SHA-256、可选签名公钥校验。

## 10. 界面与视觉（Material 3 / Google 风格）

- 设计令牌：种子色默认 Google 蓝 `#0B57D0`，可选 青绿/紫/橙；由种子生成 M3 色调板（primary/onPrimary/primaryContainer/surface/surfaceContainerLow..Highest/outline/error 等），支持亮/暗。圆角：卡片 24dp、输入 16dp、按钮胶囊、对话框 28dp。海拔用 tonal surface 而非重阴影。动效 200–300ms emphasized，减少动态效果遵循系统。
- 字体：标题用系统无衬线中文（PingFang SC / Microsoft YaHei UI）600 字重；正文 14–15px、行高 1.65；数字/耗时用等宽 `ui-monospace/SF Mono/Cascadia Mono`。
- 主窗口结构：
  - 自绘顶栏（`data-tauri-drag-region`）：应用标识「轻落」、状态芯片（待命 / 聆听中 / 执行中 / 已暂停，颜色点）、模型芯片、窗口按钮。
  - Navigation Rail（展开 200px / 收起 80px）：首页、历史、例程、设置；底部「实时」开关与「键盘快捷键」提示。
  - 首页：问候与主色渐变头图（克制）、大输入卡（多行、麦克风、发送）、模式分段按钮（预演/后台/接管/教学 + 说明 + 接管需授权提示）、快捷指令 Chips（往下滚一屏 / 打开微信 / 打开 B 站 / 总结当前屏幕）、当前任务卡（状态、计时、步骤时间线、耗时、停止按钮、确认内嵌卡、答案卡）、最近对话。
  - 历史：搜索框、按日分组列表、详情抽屉（步骤、耗时、存为例程、删除）。
  - 例程：卡片列表（名称、目标应用、步骤数、启停、运行、编辑、删除）。
  - 设置：左侧分组导航 + 右侧内容；模型服务页用服务商 Logo 色块卡片（国产/海外分区、Key 密码框、测试按钮、模型下拉、获取 Key 链接）；语音页含试听；快捷键录制器；隐私页含数据导出/删除与 App 笔记管理；关于页。
  - 引导：全屏 6 步，进度指示；权限项带状态与「去开启」；模型步骤可跳过；披露步骤需勾选同意。
- 悬浮层：`overlay` 全屏透明窗口内绘制：悬浮伙伴（带光晕的圆点/水滴形小角色，7 状态动画，跟随光标或悬停目标，文字气泡）+ 绘制层（M3 主色描边、半透明填充、编号徽章、答案卡 320px 最大宽）+ 点击穿透；`confirm` 窗口胶囊：动作标题、原因、倒计时环、取消/立即执行；支付类 error 色。
- 无障碍：键盘可达、焦点环、aria-label、对比度 AA；`prefers-reduced-motion`。
- 空状态与错误态全部中文，给出下一步按钮。

## 11. 里程碑与验收

每期结束都要：`cargo test` 全绿、`pnpm test`（如配置）与 `pnpm build` 成功、`cargo tauri build` 在 macOS 产出可启动应用；Windows 侧 `cargo check --target x86_64-pc-windows-msvc` 通过（若本机能安装该 target）。功能验收以第 4 节表格编号计数。

### M1 核心可用
范围：#1–#8、#10–#12（采集/元素/中文瞬发）、#14–#21、#24–#27、#30（run/doctor/models/notes 部分）、#31、#32、#33、#35–#38；以及 #9 Live 之外的全部 UI 框架。
交付物：工作区与内核；OpenAI 兼容 Provider 与国产预设、模型列表、测试连接；离线启发式决策；命令解析与流式规划循环；安全闸门与确认；中文瞬发；应用库；平台层（macOS/Windows 采集、输入、剪贴板、AX/UIA、OCR、输入监听、Esc×2）；Tauri 壳（托盘、单实例、全局快捷键、overlay/confirm 窗口、权限检查）；前端全部页面与引导；SQLite 历史；Demo 离线模型。
验收：
- 无 Key 启动 → 引导可走完 → Demo 任务在预演模式跑出计划与步骤；瞬发「往下滚一屏」「打开微信」等按模式正确执行/预演。
- 配置任一国产模型 Key → 真实请求流式返回命令并逐行显示；测试连接成功；Key 不出现在日志/前端存储。
- 预演不注入；后台在目标应用内操作且指针不动（macOS 实机、Windows 代码路径）；接管需授权且动键鼠即停；教学拒绝操作命令。
- 「给文件传输助手发消息」类任务触发确认，超时不执行，按 Esc×2 立即停止。
- 主窗口/overlay/confirm 截图通过视觉验收（M3 令牌、亮暗、中文排版）。

### M2 语音与增强
范围：#12 全量、#13、#21–#23、#28–#30 全量、#34、#39/#40 对应项。
交付物：cpal 采集 + VAD + 按住/点按说话；OpenAI 兼容云端转写 + 本机离线引擎 + whisper-server 兼容；系统 TTS 与 OpenAI 兼容 TTS；热词；部分转写与边听边开工；例程存储/审核/运行；App 笔记与记忆；本机控制服务；MCP stdio/HTTP 与 9 个工具；CLI 全命令；计时日志与 replay/bench；分享图。
验收：
- 按住 Alt+Space 说「小落，往下滚一屏」→ 转写 → 执行；点按模式静音自动结束；语音播报可打断；热词「轻落/微信」识别正确（以可用服务商为准）。
- 本机离线 STT 在断网情况下完成一次中文转写（模型已下载）。
- 保存例程后「运行例程 XX」能逐步回放并正确交回规划器；App 笔记只在对应应用发送；MCP 客户端可列出并调用 9 个工具；`qingluo replay` 打印六类时钟表。
- 控制服务非回环地址不可达（测试验证绑定 127.0.0.1）。

### M3 完全体
范围：#9、#10 的 Live 隐私路径、#18 细节打磨、#33 更新检查实现、#34 分享、#37 模型判定、以及第 4 节剩余全部项。
交付物：Live 模式（Qwen-Omni Realtime + 通用 OpenAI Realtime 兼容端点；音频/帧上行、转写、TTS 下行、工具调用 act/find/check/say/task、私有模式过滤）；`find`/`point "描述"` 的 AX+OCR+可选定位模型三路定位；可选的国产轻量模型决策；更新检查（镜像清单）；分享卡片导出；隐私导出/删除；打包脚本（macOS .app/.dmg、Windows .msi/NSIS）；NOTICE 与中文 README/验收清单。
验收：
- 配置 Live 服务商后可连续对话并触发一次 act；关闭/断线/Esc 正确收尾；本地 STT 开启时 Live 被禁用。
- `point "登录按钮"` 在 Demo 页面通过 OCR 定位；无 AX 的应用仍可完成一条两步任务。
- 更新检查对无效/不可达清单给出中文提示且不影响使用；导出包含数据库、配置（不含 Key）、日志；删除后本地数据清空。
- 全量验收清单逐项勾选；未能在本机验证的 Windows 实机项明确列出并给出验证步骤。

## 12. 风险与应对

| 风险 | 应对 |
|---|---|
| macOS 权限（录屏/辅助功能/输入监控/麦克风）在开发环境无法自动化授予 | 全部能力走 `Platform` trait；Mock/Demo 完成单测与离线演示；真机项由用户点一次权限后验收；引导页直达系统设置 |
| Windows 无法本机实测 | 代码按 `cfg(windows)` 分离并尽量纯逻辑复用；交叉 `cargo check`；提供 Windows 手工验收清单（PowerShell 脚本 + 步骤） |
| `xcap`/`enigo`/`rdev` 在两端行为差异或 crate 版本问题 | 计划阶段先做最小技术验证（采集一帧、输入一次、监听一次）；失败时换原生 API 直写，trait 不变 |
| 本机 sherpa-onnx 打包困难 | 技术验证先行；保留 whisper-server 本机方案；设置里明确引擎与模型来源；模型下载支持 ModelScope 直链与手动放置 |
| 国产 Live Realtime 协议差异 | 用「OpenAI Realtime 兼容端点」抽象 + Qwen 预设；若某家协议不同，首版列为自定义端点并给出文档，不阻塞其余功能 |
| 国产应用 AX/UIA 树弱导致后台模式失败 | 视觉 + OCR 兜底；后台操作退回目标窗口输入；教学/接管模式不依赖 AX；验收用简单目标应用 |
| 过度弹确认导致用户关闭确认 | 只对不可逆/敏感类确认；普通点击、输入、滚动不弹；倒计时默认 30 秒且可调 |
| 范围过大导致每项半成品 | 按第 4 节编号建验收清单；M1/M2/M3 分期；每期结束构建与测试通过才算完成 |
| EDR/杀毒对模拟输入的拦截 | 文档说明；不注入系统进程；提供「预演模式」供用户先观察行为 |

## 13. 测试策略

- Rust 单测：`commands` 解析（含引号/转义/中文内容/#N/draw 全语法）、`instant` 中文匹配（正例/反例/中文数字/15 秒窗口）、`safety` 场景矩阵（发送/删除/支付/凭据/教学/关闭确认/静态拒绝）、`providers` SSE 解析与错误脱敏（本地 mock HTTP）、`planner` 循环（FakeProvider + MockPlatform：流式逐行、done、超时、取消、确认拒绝）、`routines` 提炼与回放、`apps` 别名、`control` JSON-RPC 鉴权与回环绑定。
- 平台层：纯逻辑（坐标缩放、DPI、变化门控、元素指纹、剪贴板恢复、安全字段过滤）单测；原生调用用 `#[ignore]` 或手测清单。
- 前端：`pnpm typecheck` + `pnpm build`；可选 Vitest 覆盖 stores/格式化；用 Playwright 对 Vite 预览（mock Tauri IPC）截图核对引导、首页、设置、悬浮伙伴、确认胶囊的亮暗主题。
- 端到端（离线）：`cargo run -p qingluo-cli -- run --provider fake:demo --text "..."` 产出任务与 replay 表；`qingluo mcp` 用脚本发 initialize/tools/list/tools/call。
- 构建：`cargo tauri build`（macOS）；`cargo check --target x86_64-pc-windows-msvc`（如 target 可装）；`cargo test --workspace` 在 macOS 通过，Windows 专属模块用 `cargo check` 覆盖类型。

## 14. 交付物

- 可运行源码（工作区 + Tauri 应用 + 前端 + CLI）。
- macOS 构建产物（路径在 README 写明）；Windows 打包脚本与交叉检查结果。
- `docs/`：本设计、实施计划、验收清单（含 Windows 实机手工步骤）、NOTICE（上游 MIT 致谢）。
- 中文 README：功能、安装、权限、模型配置、隐私说明、开发与测试命令。

## 15. 已定决策与留给构建者的决定

已定（用户）：平台仅 macOS + Windows；M1+M2+M3 全部完成；Tauri 2；Google（Material 3）风格；功能完整复刻并中国化。
我的决定（用户未反对即为同意）：应用名「轻落」/qingluo；方案 A Rust 单内核；国产优先的模型与语音预设；默认快捷键 `Alt+Space`；后台为默认模式；不保留 Linux/移动端、ChatGPT 订阅、Gemini Computer Use、Dexter；不绕过验证码；未签名分发。
留给构建者：crate 具体版本与少量可替换选型（如 sherpa-onnx 的接入方式）、内部事件字段命名、颜色令牌具体数值、提示词措辞、Demo 脚本内容、单测组织方式。

## 16. 构建者评审后的补充决定（我的决定，用户可推翻）

构建者评审提出 5 个会影响计划的问题；其中 4 个由我直接定，1 个不阻塞：

1. **参考服务商与真实 Key**：以**阿里云百炼**为「单 Key 打通全链路」的参考服务商（通义千问视觉模型 + Fun-ASR/Paraformer 转写 + CosyVoice 播报 + Qwen-Omni Realtime），硅基流动为第二参考（转写/播报/多模型聚合），DeepSeek 用于纯文本低成本规划。开发与单测默认不依赖真实 Key（Fake/Demo Provider）；真实端点验收在用户提供 Key 后进行，适配器按各家公开的 OpenAI 兼容规范实现并容错。不在代码或日志中写死任何 Key。
2. **视觉基线与纯文本模型**：Provider/模型带能力位（`vision`、`tools`、`audio_in`、`audio_out`、`realtime`）。默认推荐规划模型为**支持视觉的国产模型**（百炼 Qwen-VL 系列 / 火山方舟豆包视觉系列 / 智谱 GLM-V / Kimi 视觉 / 硅基流动视觉模型）；DeepSeek 等纯文本模型可选，选中时自动切换为「OCR 文本 + 辅助功能元素树」纯文本规划路径并在界面提示「该模型看不到截图，定位精度会下降」。
3. **Windows 环境**：开发期没有 Windows 真机或 CI。Windows 侧完成标准 = `cargo check --target x86_64-pc-windows-msvc` 通过 + 平台无关逻辑单测通过 + 交付《Windows 实机验收清单》（逐步操作与预期结果，含 UIA、WGC、overlay 穿透、后台输入、凭据管理器、SAPI、系统 OCR 中文语言包）。Windows 专属代码尽量薄，逻辑下沉到可跨平台单测的纯函数。
4. **上游 Rust 代码复用**：允许参考并改写上游 MIT 的 Rust 代码（`clients/core`、`clients/windows`、`clients/linux` 中的平台无关逻辑与 Windows UIA/后台输入/钩子/采集思路）作为起点，在 `NOTICE` 中保留版权与 MIT 声明；不直接依赖上游 crate，避免被其 wire 兼容约束。
5. **节奏与优先场景**：用户已要求 M1、M2、M3 全部完成，因此连续实施到 M3，不设逐期人工验收闸门；每期结束必须 `cargo test`、前端构建、macOS `cargo tauri build` 通过后再进入下一期。无硬期限。旗舰演示场景定为：**预演「给微信文件传输助手发消息」→ 确认胶囊出现 → 取消/超时均不发送 → Esc×2 立即停止**，在 M1 优先跑通（真实微信以 Windows/macOS 手工验证，自动化测试用 Demo/Fixture 应用与 MockPlatform）。
