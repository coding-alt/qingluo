# 轻落语音与实时模式改造设计

日期：2026-12-19

## 背景

1. 长按语音按钮说话时，首页在输入卡片上方条件渲染「正在聆听」卡片（`TalkBanner`），插入瞬间把输入卡片和按钮向下推，鼠标指针离开语音按钮。
2. 左侧「实时」对话模式依赖阿里云百炼 Qwen-Omni Realtime（WebSocket + 百炼 Key），未配置 Key 时无法开启；用户希望语音能力本机优先，不再强依赖在线语音服务。
3. 语音识别当前有云端 / 本机 Whisper / 本机 Whisper 服务三种；语音播报有系统 / 云端 / 关闭。用户要求收敛为：
   - ASR 两种模式：默认 macOS 自带 Apple Speech Framework（`SFSpeechRecognizer`）；可配置 API。
   - TTS 三种模式：默认 Edge-TTS（可选音色）；macOS 自带；可配置 API（另保留关闭播报）。

## 目标

- 长按说话全程布局不发生任何跳动，指针始终停留在语音按钮上。
- ASR 默认开箱即用（macOS 系统语音识别，无需任何 Key）；仍可切换到 OpenAI 兼容转写 API。
- TTS 默认可用的 Edge-TTS 中文音色并可选音色；可选 macOS 自带 `say`；可配置 OpenAI 兼容 `/audio/speech`；可关闭播报。
- 实时对话模式不再要求百炼 Key，改为基于当前 ASR + 规划/执行链路 + TTS 的本地语音闭环，默认 Mac ASR + Edge-TTS 即可工作。

## 非目标

- 不改动规划模型、工具调用、安全确认、例程、权限等既有链路。
- 实时模式的「理解与回答」仍使用「设置 → 模型服务」中配置的规划模型（未配置时走现有演示模型）；不新增内置本地大模型。
- 不实现实时模式下的「说话打断播报」（barge-in）；保留开关停止、Esc×2 停止、任务结束。
- 实时模式每句独立提交任务，不把上一轮对话内容注入规划提示词（多轮指可连续说多句，而不是上下文追问）。
- 不支持 Windows 的 Apple Speech；Windows 下选择 Apple 模式会给出明确错误并引导切到可配置 API。
- 不改变 Edge-TTS 的在线本质：它免 Key 但需要联网；失败时自动回退到系统自带语音。

## 方案

### 1. 长按说话布局修复

- 移除 `Home.tsx` 文档流中的条件 `TalkBanner` 与 `LiveBanner`（两者都会在出现时挤压输入卡片）。
- 新增固定在主内容区底部居中的「语音状态浮条」（`position: fixed`，不占布局）：长按说话时显示「正在聆听 / 松开即可发送」、实时部分转写文本与「完成」按钮；实时模式时显示实时状态、转写/回答摘要与「结束实时」按钮。
- 浮条不覆盖输入卡片与语音按钮的命中区域；语音按钮保留 `setPointerCapture`，按下到松开的坐标不再变化。
- 其他页面（设置页试说）不受影响。

### 2. 语音识别（ASR）两种模式

配置 `SttEngine` 改为：

- `apple`（默认）：macOS Apple Speech Framework（`SFSpeechRecognizer`）。
- `cloud`：现有 OpenAI 兼容 `/audio/transcriptions` API（服务商预设、Base URL、模型、Key、语言、热词保持不变）。

序列化兼容：旧配置的 `local`、`server` 反序列化为 `apple`（`#[serde(alias = ...)]`）；旧 `cloud` 保持不变。`SttConfig::default()` 默认 `apple`。

macOS 实现：

- 新增 Objective-C 桥接 `crates/qingluo-core/src/voice/apple_speech.m`（由 `build.rs` 用 `cc` 编译，链接 `Speech`、`AVFoundation`、`Foundation`）与 Rust 封装 `voice/apple_speech.rs`。
- C 接口：请求/检查语音识别授权；检查指定 locale 可用性；对 WAV 文件执行一次 `SFSpeechURLRecognitionRequest` 并阻塞等待最终结果（带超时）；释放返回字符串。授权回调与识别回调通过信号量等待，不阻塞主线程（Rust 侧用 `spawn_blocking`）。
- 优先 `requiresOnDeviceRecognition = true`（当 `supportsOnDeviceRecognition` 为真）；失败时自动重试一次非 on-device（Apple 系统识别服务）。
- `AppleSpeechStt` 实现 `SttEngine`：把 16 kHz 单声道 WAV 写入临时文件，调用桥接后删除临时文件；language 映射 `zh → zh-CN`、`en → en-US`、`auto → zh-CN`。
- 授权时机：`start_talk` / `start_live` 在开始录音前先调用桥接的授权检查/请求（首次会弹系统授权框，等用户选择后再开始采集），避免说完第一句才弹框丢句；`transcribe` 内部仍兜底检查一次。授权被拒绝时返回中文错误，提示到「系统设置 → 隐私与安全性 → 语音识别」开启「轻落」。
- `build_stt` 对 Apple 模式仍返回引擎；是否已授权在启动听写/实时前检查（不新增权限页字段，避免扩大改动面）。
- `src-tauri/Info.plist` 增加 `NSSpeechRecognitionUsageDescription`。
- 部分转写：Apple 模式把部分转写间隔放宽到约 2 秒（通过 `SttEngine` 可选方法或 `build_stt` 返回间隔），避免频繁创建识别任务。
- 非 macOS 平台选择 `apple` 时 `build_stt` 返回明确错误，UI 提示改用可配置 API。
- 界面与配置路径移除 Whisper / Whisper 服务入口；保留旧 Rust 模块与测试不删除（避免大范围改动），但不再从 `build_stt` 可达。CLI 中相关诊断文案同步更新。

### 3. 语音播报（TTS）三种模式

配置 `TtsEngine` 改为：

- `edge`（默认）：Edge-TTS 在线音色，免 Key，支持音色选择。
- `mac`：macOS `say` / Windows SAPI（`#[serde(alias = "system")]` 兼容旧值）。
- `cloud`：现有 OpenAI 兼容 `/audio/speech`。
- `off`：关闭播报。

音色字段按引擎分开，避免切换引擎时互相覆盖：`edge_voice`（默认 `zh-CN-XiaoxiaoNeural`）、`mac_voice`（默认空，表示自动选择中文系统音色）、`voice`（沿用旧字段，作为云端 API 音色，旧配置兼容）。`TtsConfig::default()`：`engine = edge`、`enabled = true`。`enabled` 由 `engine != off` 推导并在 `set_config` / 前端切换时保持同步（修复当前 `enabled` 默认 false 导致播报不生效的问题）。旧配置 `engine: "system"` 迁移为 `mac`，其旧 `voice` 仍留在云端字段、`mac_voice` 为空，因此不会把 `CosyVoice...` 传给 `say`；旧配置 `engine: "off"` 保持关闭，其余旧配置升级后按所选引擎生效。

Edge-TTS 实现（新 `voice/edge_tts.rs`，Rust 原生，不依赖外部 Python/CLI）：

- 使用现有 `tokio-tungstenite` 连接 Edge 朗读 WebSocket（含 `TrustedClientToken`、按 Windows file time 向下取整 5 分钟计算的 `Sec-MS-GEC`、`Sec-MS-GEC-Version`、`ConnectionId` 与浏览器 UA 头）。
- 发送 `speech.config` JSON 与 SSML（XML 转义文本、`voice` 来自配置、`rate` 由 `speed` 换算成 `±N%`、输出格式 `audio-24khz-48kbitrate-mono-mp3`）。
- 接收二进制音频帧（跳过 2 字节头长度 + 头文本）累积 MP3，收到 `turn.end` 后交给现有 `play_mp3_blocking` 播放；全程检查取消令牌与中断标志，支持 `stop()`。
- 连接/合成失败时在 macOS 上自动回退到 `SystemTts`（默认音色），保证断网也可播报；其他平台返回错误。
- 内置中文音色表（如 `zh-CN-XiaoxiaoNeural` 晓晓、`zh-CN-XiaoyiNeural` 晓伊、`zh-CN-YunxiNeural` 云希、`zh-CN-YunjianNeural` 云健、`zh-CN-YunyangNeural` 云扬、`zh-CN-XiaochenNeural` 晓辰、`zh-HK-HiuMaanNeural`、`zh-TW-HsiaoChenNeural` 等），由核心导出给前端下拉；配置中若为列表外音色也原样显示与使用。
- 单测覆盖：SSML 转义与 rate 计算、音频帧解析、WebSocket 消息构造；真实合成作为手工/忽略测试，并配合失败回退测试。

macOS 自带播报：沿用 `SystemTts`（`say -v <voice> -r <rate>`）。新增 Tauri 命令读取 `say -v ?` 里的中文音色供设置页下拉选择（读取失败时退回手动输入音色名）。

可配置 API：保留现有 Base URL / 模型 / 音色 / Key 字段与逻辑。

### 4. 实时对话模式（本地语音闭环）

移除 Qwen-Omni / OpenAI Realtime WebSocket 依赖，改为顺序式本地语音循环（新 `crates/qingluo-core/src/live/` 实现）：

- 配置 `LiveConfig` 精简为 `{ silence_ms: u32（默认 800） }`；旧配置里的 `kind/endpoint/model/keyAccount/speak` 被 serde 忽略。是否朗读只由 TTS 引擎（`edge/mac/cloud` 开，`off` 关）决定。移除 `live.key_account()` 在钥匙串扫描中的使用。
- `start_live` 检查：未运行中、已同意数据披露（保留现有要求）、能构建 ASR（默认 Apple 无需 Key）、停止当前听写；不再检查百炼 Key，也不再因「本机语音识别」而禁用。
- 主循环（可取消）：
  1. 启动麦克风采集与能量 VAD，发出 `LiveState { state: "listening" }`。
  2. 检测到说话并静音超过 `silence_ms` 后结束本句，停止采集；把本句 16k 单声道 WAV 交给当前 `SttEngine` 转写。
  3. 转写为空则继续监听；命中停止词（「停止」「结束实时」「退出实时」）则结束实时模式；否则发出 `LiveState { state: "transcript", detail: 文本 }`。
  4. 若有正在执行的任务先停止；调用 `core.submit_task(&text, "live")`；提交失败（如私有目标未运行）时发出 `notice` 与 `LiveState { state: "listening" }` 后继续监听，不结束实时模式。执行期间发出 `thinking`；若收到 `ConfirmRequest` 则发出 `tool` 状态（detail「等待屏幕确认」），麦克风保持关闭并等待任务结果（沿用 `confirm_timeout_s` 超时）。监听 `CoreEvent::Speak`，任务结束且未播报时若有 summary 则通过 speak hook 播报。
  5. 若 TTS 未关闭且安装了 `CoreHooks.is_speaking`：发出 `speaking` 状态并轮询直到播报结束（带超时）；TTS 关闭时跳过该状态。然后重新启动采集回到监听，形成多轮对话。
  6. 转写错误：Apple 授权被拒绝/不可用属于不可恢复错误，结束实时模式并发出错误通知；云端/网络类临时错误发出 `notice` 后继续监听（不自动结束）。
- 停止：`stop_live` 取消令牌、停止采集与播报、清空任务（如需）、发出 idle 与 `live_active=false`。`Esc×2` 沿用现有 `stop_live` 路径。长按说话快捷键启动听写时若实时模式在运行，先停止实时模式，避免争用麦克风。
- 删除旧的 `live/realtime.rs`、`live/tools.rs` 及对应云端协议测试；`CoreHooks.live_audio` / `LiveAudioPlayer` 不再使用（可一并清理）。
- 新增 `run_live_session` 纯逻辑循环（接收音频通道和 `SttEngine`），用模拟音频与 `FakeStt` 单测：多句轮转、提交任务、停止词退出、取消退出、播报等待。

### 5. 界面与文案更新

- `src/types.ts`、`src/mock.ts`、`src/api.ts`、`src/store.ts` 同步新配置枚举与实时状态（`LiveConfig` 仅剩 `silenceMs`，新增 `TtsConfig.edgeVoice/macVoice`）。
- `VoiceSection`：
  - ASR：两个选项「macOS 自带语音识别（Apple Speech）」默认、「可配置 API」；Apple 模式说明授权与离线优先，并保留试说按钮与识别结果。
  - TTS：四种选项「Edge-TTS（默认）」、macOS 自带、可配置 API、关闭播报；Edge 模式显示音色下拉与说明；macOS 模式显示音色下拉（或输入）；保留语速与试听。
- 左侧 Rail 实时开关 Tooltip 改为「开启实时对话（使用当前语音识别与播报，无需百炼 Key）」。
- 首页实时横幅/聆听浮条使用新状态文案（正在聆听 / 正在识别 / 正在思考 / 正在播报 / 正在执行）。
- Onboarding 数据披露与 About 文案不再声称实时模式默认使用百炼 Qwen-Omni；说明实时模式使用当前语音服务与规划模型。
- CLI 的 `doctor` / 状态输出适配新枚举（`apple/cloud`、`edge/mac/cloud/off`），去掉实时模式对百炼 Key 的依赖描述。

## 测试与验证

- Rust：配置默认值与旧值迁移、`build_stt` / `build_tts` 分支校验、Edge-TTS SSML/帧解析/回退、实时会话循环、现有语音与任务测试更新后全部通过。
- 前端：`pnpm typecheck`、`pnpm build`；`cargo check`（含 src-tauri）。
- 手工验证（需要真实 Mac 环境）：
  1. 长按语音按钮全程按钮不位移，鼠标不离开按钮，松开正常发送。
  2. 首次使用 Apple Speech 弹出语音识别授权，授权后识别中文；设置页试说可用。
  3. Edge-TTS 试听与回答播报可出声、可选音色；断网时回退到系统语音；切换引擎后旧音色不会串用。
  4. 左侧开启实时对话无需 Key，可连续多轮语音问答/执行，停止词与开关可结束。
  5. `bash scripts/verify.sh` 通过。

## 风险与说明

- Apple Speech 首次授权、`supportsOnDeviceRecognition` 在不同 macOS/语言下的表现需真机验证；`Info.plist` 缺 key 会崩溃，必须加入。
- Edge-TTS 非官方接口，微软可能调整协议或校验；已设计失败回退到系统语音，若彻底失效可在设置页切到 macOS 自带或自定义 API。
- 本地实时闭环是「说完一句 → 识别 → 规划 → 播报」的轮次延迟，不是双向流式实时；等待播报结束期间不采集，避免自听。
- 实时对话中的联网程度取决于所选 ASR/TTS/规划模型：默认 Apple 识别（可离线）+ Edge-TTS（需联网）+ 配置的规划模型（需联网或演示）。
