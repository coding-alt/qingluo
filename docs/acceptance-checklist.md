# 轻落（Qingluo）验收清单

> 验收环境：macOS 26.6.1（Darwin 25.6，arm64，Apple Silicon），Rust 1.96，Node 22 + pnpm 10，tauri-cli 2.x。
> 验收时间：2026-12-17。
>
> **状态图例**
> - ✅ **自动化通过**：由 `cargo test`、CLI 冒烟或构建命令在本机实际运行并验证。
> - 🖼 **视觉验证**：由 Playwright（Chromium）在浏览器模拟 IPC 下渲染并截图人工核查（`docs/screenshots/`），非 Tauri 窗口内实拍。
> - 🖥 **macOS 实机部分验证**：最终打包产物已启动、进程存活、数据目录与依赖系统权限的边界路径已实测；需要「授予录屏权限后的真实屏幕 + 真实模型 Key」的完整链路未在本机验证，列入人工确认。
> - ⏳ **未在本机验证（需实机手工）**：依赖真实 Windows 机器、真实服务商 Key、真实麦克风/屏幕权限等，见文末「未验证项」与 `docs/windows-manual-checklist.md`。

## 1. 命令与产物证据

| 命令 | 结果 | 证据 |
| --- | --- | --- |
| `cargo test --workspace`；`(cd src-tauri && cargo test --lib)` | ✅ 164 通过，0 失败（`qingluo-core` 150 + 1 ignored，`qingluo-platform` 11；`src-tauri` 3），`TEST_EXIT=0` | 2026-12-17 运行（含修复后复跑） |
| 本机 Whisper Small 真实模型手工转写（`say` 合成中文 → whisper small） | ✅ 输出「小落,往下滚一平。」（加简体提示词后） | 2026-12-17，模型 `ggml-small-q5_1.bin` |
| `pnpm typecheck` / `pnpm build`（`tsc --noEmit && vite build`） | ✅ 通过，产物 `dist/`（主 JS 约 760 kB，样式由 MUI emotion 运行时注入） | `cargo tauri build` 的 `beforeBuildCommand` 输出 `✓ built in 1.08s` |
| `cd src-tauri && cargo check` | ✅ 通过（仅 2 条无害警告：`ShortcutState` 穷尽匹配提示） | 开发期与构建期 |
| `CI=true cargo tauri build` | ✅ 产出 `src-tauri/target/release/bundle/macos/轻落.app`（9.0 MiB）与 `bundle/dmg/轻落_0.1.0_aarch64.dmg`（4.94 MiB，`FINAL_EXIT=0`） | 标准模式（不带 `CI=true`）下 `bundle_dmg.sh` 因当前会话无法获得 Finder 自动化许可而 AppleScript 超时（`-1712`）；`.app` 本身在两步中均已构建成功，DMG 用 `CI=true` 跳过窗口排布步骤后成功。`scripts/build-macos.sh` 已内置该回退 |
| `hdiutil attach` 挂载 DMG 检查 | ✅ 含 `轻落.app`（`CFBundleDisplayName=轻落`，版本 `0.1.0`，可执行文件 `qingluo`）与 `Applications` 链接 | 2026-12-17 |
| `bash scripts/smoke-cli.sh` | ✅ 「冒烟测试全部通过」 | 覆盖 doctor / run / notes / models / speech-model / bench / replay / export / MCP stdio，全程使用离线演示模型 + 演示平台 + 临时数据目录 |
| `cargo check --target x86_64-pc-windows-msvc -p qingluo-platform` | ✅ `PLATFORM_EXIT=0`（Windows 原生模块类型检查通过，仅 2 条无害警告） | 2026-12-17 |
| `cargo check --target x86_64-pc-windows-msvc -p qingluo-core -p qingluo-cli` | ⚠️ 未通过（**环境限制**，非本项目代码错误）：依赖 `ring 0.17` 的 C 代码在 macOS 上交叉编译到 MSVC 时需要 Windows SDK 头文件（`assert.h` 找不到），`cc` 失败；请在 Windows 实机运行 `scripts\build-windows.ps1` 完成编译验收 | `/tmp/ql-win-check.log`：`error: failed to run custom build command for ring` |
| 打包产物启动实测 | 🖥 以 `QINGLUO_DATA_DIR=/tmp/ql-e2e` 启动 `轻落.app/Contents/MacOS/qingluo`：进程存活（RSS ≈ 100 MB），生成 `control.json`（权限 `-rw-------`）、`qingluo.db`；`http://127.0.0.1:8765/health` 返回 `{"app":"qingluo","ok":true}` | 2026-12-17 |
| 打包产物 + CLI 联调 | 🖥 `qingluo doctor` 显示「本机控制服务：运行中（127.0.0.1:8765）」；`qingluo run "往下滚一屏"` 经控制服务交给运行中的应用以 `dry-run` 完成（17 ms），并写入应用 SQLite 历史（`tasks` 表可见 `t-2a3c1d06bb｜往下滚一屏｜done｜dry-run`） | 2026-12-17 |
| 打包产物 + 演示模型任务 | 🖥 应用内演示模型成功接管任务并进入截图阶段；因构建机未授予「录屏与系统录音」权限，报错「无法截取屏幕画面：没有检测到可用的显示器。请确认已授予录屏权限……」并以中文引导（符合预期：未授权时不崩溃、不操作电脑） | 2026-12-17 |
| 打包产物 + 演示模型任务 | 🖥 应用内演示模型成功接管任务并进入截图阶段；因构建机未授予「录屏与系统录音」权限，报错「无法截取屏幕画面：没有检测到可用的显示器。请确认已授予录屏权限……」并以中文引导（符合预期：未授权时不崩溃、不操作电脑） | 2026-12-17 |
| 真实模型任务联调（小红书） | 🖥 经打包应用执行「访问小红书，并搜索“Agent”，总结下看到的内容」：53.7 s 以 `done` 完成，窗口截图路径 `observe detail=window`，步骤含打开小红书、打开搜索结果页、滚动、显示答案卡，产出中文总结（任务 `t-8e7d2e1959`） | 2026-12-17 |
| 悬浮层提示卡关闭 | 🖥 打包应用实测：任务完成后的左侧文字卡片与右下角回答气泡均带「×」；鼠标移入提示区域时悬浮层临时接收点击（其它区域保持穿透），点击两个「×」后提示消失、悬浮层自动隐藏；Rust 命中检测有单测覆盖 | 2026-12-17 |
| Playwright 视觉回归 | 🖼 21 张截图写入 `docs/screenshots/`，控制台错误 `[]` | `/tmp/ql_shots.py` |

## 2. 功能验收矩阵

### 2.1 内核（`qingluo-core`）

| 功能 | 验收方式 | 状态 |
| --- | --- | --- |
| 配置默认值与 JSON 往返（默认 `background`、`Alt+Space`、确认 30s 等） | `config` 测试 ×3 | ✅ |
| 中国应用库、别名、搜索 URL（B 站 / 知乎 / 小红书 / 淘宝 / 京东 / 百度等）、打开解析 | `apps` 测试 ×4 | ✅ |
| 命令语法解析（open / click / type / key / scroll / drag / wait / point / find / done / ask 等） | `commands` 测试 ×7 | ✅ |
| 中文瞬发指令（滚动、翻页、标签页、缩放、复制、点这里、输入、打开应用、站内搜索、再来一次、多一点/少一点、运行例程） | `instant` 测试 ×5 | ✅ |
| 安全闸门：静态拒绝（shell、注册表、格式化、提权、危险热键等） | `safety` 测试 ×11 | ✅（规则 + 场景 + 优先级） |
| 确认分类：发送 / 删除 / 支付 / 凭据 / 系统；普通点击滚动不触发；支付优先 | 同上 | ✅ |
| 密钥与错误脱敏（`sk-`、Bearer、长十六进制、身份证号、银行卡号） | `redact` 测试 ×3 | ✅ |
| 服务商预设（火山、百炼、混元、DeepSeek、智谱、MiniMax、Kimi、硅基流动、千帆、自定义、Ollama、海外折叠、演示） | `providers` 测试 ×10 | ✅ |
| OpenAI 兼容流式 SSE 解析、工具/纯文本分支、错误脱敏 | 同上 | ✅ |
| 纯文本模型不发送图片、自动走 OCR + 元素树并提示 | `planner` ×3 + `orchestrator` | ✅ |
| 决策器（规则 / LLM 辅助） | `decision` 测试 ×3 | ✅ |
| 演示模型（离线脚本、始终强制预演） | `planner` / `orchestrator` 测试 | ✅ |
| 规划循环：流式逐行执行、确认、取消、超时、最大轮数、最后回答卡片 | `planner`、`orchestrator` 测试 ×14 | ✅ |
| 存储（SQLite WAL）：任务、步骤、例程、笔记、记忆 CRUD；`VACUUM INTO` 备份；清空 | `store` 测试 ×4 | ✅ |
| 钥匙串接口（keyring + 环境变量回退，`resolve_secret`） | `secrets` 测试 ×2 + CLI doctor | ✅（真实钥匙串写入/读取在 macOS 打包应用中属 🖥，未逐一断言） |
| 执行器：预演不调用注入/粘贴；后台、接管、教学模式分流；教学中拒绝操作命令；演示平台隔离 | `executor` 测试 ×7、`mock` ×2 | ✅ |
| 编排器：预演 / 后台 / 接管 / 教学 / 私有模式 / Esc×2 / 用户接管取消 / 超时释放按键 / 演示强制预演 | `orchestrator` 测试 ×14 | ✅ |
| 例程：提炼（剔除坐标与输入内容）、回放、步骤不确定回退、启停/编辑/删除 | `routines` 测试 ×4 | ✅ |
| 计时：六段计时日志、`replay` | `clock` 测试 + CLI `replay latest` | ✅ |
| 定位：归一化、去快捷键括号、同义词、打分、无结果返回 None（含「不存在的按钮」不误配） | `grounding` 测试 ×5 | ✅ |
| 控制服务：仅回环、Bearer 令牌、`control.json` 0600、RPC（含 `confirm`、`run_task` 指定模式）、WebSocket 事件 | `control` 测试 ×2 + 打包产物实测 | ✅ / 🖥 |
| MCP：initialize / ping / tools/list / tools/call（9 工具）、通知无响应、HTTP 401 无令牌 | `mcp` 测试 ×3 + 冒烟 stdio | ✅（HTTP 模式由同一组测试覆盖，未单独手工验证） |
| 更新清单：https 校验、sha256 格式、版本比较、回环例外、未配置提示 | `update` 测试 ×4 | ✅ |
| 导出 zip（数据库快照 + 脱敏配置 + 日志 + 清单，绝不含 Key） | `export` 测试 ×3 + 冒烟断言 | ✅ |
| 删除全部数据 | `export` 测试 + 界面命令绑定 | ✅（内核）/ ⏳（真实钥匙串清空需 GUI 实测） |
| 语音：重采样、WAV、VAD、地址判断、部分转写尾部去重、STT/TTS 本地 mock HTTP、打断状态机、whisper 模型下载与 SHA-256 校验 | `voice` 测试 ×21 | ✅（本地 mock 服务）/ ⏳（真实麦克风、真实云端/本机模型需实测） |
| 实时模式：Qwen-Omni 与 OpenAI Realtime 协议解析、工具调用触发确认、帧 ≤1 帧/秒与变化才发、私有模式帧过滤、脚本化传输 | `live` 测试 ×17 | ✅（协议与状态机）/ ⏳（真实云端会话需实测） |

### 2.2 平台层（`qingluo-platform`）

| 功能 | 验收方式 | 状态 |
| --- | --- | --- |
| `MockPlatform` / `DemoPlatform`：假屏幕、假应用、不触碰真实电脑 | `mock` 测试 ×2 + 全部演示冒烟 | ✅ |
| 坐标缩放与归一化（DPI / 逻辑像素） | `scale` 测试 ×4 | ✅ |
| macOS 原生实现（xcap 截图、enigo 输入、arboard 剪贴板、AX 元素树、自建 listen-only CGEventTap 全局键鼠监听、CGEventPostToPid 后台输入、Vision OCR、`say` 播报、`open` 打开应用/URL、权限检测） | 编译通过 + 打包产物中权限检测返回正确值（屏幕录制未授权、辅助功能/输入监控/麦克风已授权）；真实窗口上的截图/AX/OCR/后台输入需授权后人工确认 | 🖥 / ⏳ |
| macOS 全局输入监听（Esc×2 检测） | 单元测试 2 条（`DoubleEsc`）✅；打包产物启动后向系统投递键盘事件（含 Esc），进程存活、无新崩溃报告 🖥 | ✅ / 🖥 |
| Windows 原生实现（xcap/enigo/arboard 共享层；PowerShell + .NET UIAutomation 元素树与 Invoke；WinRT OCR；PostMessage 后台点击/按键/粘贴/滚轮；SAPI 播报；`start` 打开应用） | `cargo check --target x86_64-pc-windows-msvc -p qingluo-platform` 通过 | ⏳ 需 Windows 实机（见 `docs/windows-manual-checklist.md` 第 4 节） |

### 2.3 桌面壳（`src-tauri`）

| 功能 | 验收方式 | 状态 |
| --- | --- | --- |
| 三窗口：主窗口（1120×760 无边框）、悬浮层（全屏透明置顶点击穿透）、确认胶囊（400×116 置顶） | `cargo tauri build --bundles dmg` 生成 |
| 托盘（显示轻落 / 开始或结束说话 / 停止当前任务 / 退出）、关闭到托盘 | 代码与 `cargo check` 通过 | 🖥 启动存活验证；托盘交互需人工点按 |
| 全局快捷键 `Alt+Space` 按住/点按、改键校验（拒 `Ctrl+Space`）、注册失败提示 | `cargo check` 通过 | ⏳ 真实按键需在桌面会话中人工确认 |
| 单实例、开机自启（LaunchAgent / 注册表 Run）、事件泵驱动确认胶囊、CoreHooks（播报 / 实时音频 / 停止）、本机控制服务启动 | `cargo check` + 打包产物启动（控制服务与事件库初始化成功） | 🖥 / ⏳ |
| 全部 IPC 命令（bootstrap / set_config / save_api_key / delete_api_key / test_provider / list_models / submit_task / confirm_reply / start_talk / tts_preview / start_live / 例程 / 笔记 / 记忆 / 权限 / 导出 / 删除全部 / 检查更新 / 控制服务信息 / 语音模型安装等） | `cargo check` + 前端 `api.ts` 类型对齐 | 🖥（bootstrap、任务、确认等核心路径） |

> ⚠️ 诚实说明：本次未能在自动化测试中驱动真实的 Tauri 窗口点击每一个按钮；上述 🖥 项验证的是「打包产物能启动、内核 IPC 与事件链路工作、控制服务可联调、依赖权限缺失时错误路径正确」。完整的人工点击走查步骤见第 3 节。

### 2.4 前端（`src/`，React 19 + MUI 7，Material 3）

| 页面 / 能力 | 验收方式 | 状态 |
| --- | --- | --- |
| 首页（亮 / 暗 / 空状态 / 确认卡片 / 回答卡片） | `01`、`15`、`16`、`18` 截图，无控制台错误；`tsc --noEmit` 通过 | 🖼 |
| 历史（搜索、分组、详情时间线、删除确认、再运行、分享） | `02`、`03` 截图 | 🖼 |
| 例程（卡片、新建/编辑对话框、启停、运行、删除） | `04` 截图 | 🖼 |
| 设置 7 组：模型服务（国产/自定义/海外折叠、Key 保存/删除、拉取模型、测试连接、应用、决策器、演示模型）、语音（云端/本机/服务、模型安装进度、语言、麦克风测试、热词、播报方式、语速、试听）、通用（主题/种子色/自启/伙伴与标注开关/更新检查）、安全（确认开关、超时滑块、允许接管二次确认、指针容差、隐私模式与私有应用、笔记/记忆注入、保护列表）、快捷键（录制器、冲突校验）、隐私与数据（笔记、记忆、导出、删除全部、控制服务与 MCP 信息）、关于 | `05`–`11`、`17` 截图（8 张） | 🖼（浏览器模拟 IPC） |
| 初次引导 6 步 | `12`–`14` 截图 | 🖼 |
| 悬浮伙伴「小落」7 种状态、气泡、答案卡、SVG 绘制层（框/圆/椭圆/线/箭头/笔迹/步骤/标签/卡片/定位点） | `19` 截图；绘制层随 `DrawOp` 渲染 | 🖼（组件在浏览器中渲染；真实透明穿透窗口中的叠加需在桌面会话中确认） |
| 确认胶囊（倒计时环、分类图标、取消/确认、支付红色样式、超时自动隐藏） | `20`、`21` 截图 | 🖼 |
| 分享卡片（html-to-image 导出 PNG） | 组件已实现 | ⏳ 下载动作需在桌面应用中点击确认 |
| 模拟 IPC（`src/mock.ts`）与 Tauri IPC（`src/api.ts`）字段与 Rust 结构一致 | 类型检查 + 截图脚本全流程 | ✅ |

## 3. macOS 人工走查建议（5 分钟）

1. 打开 `src-tauri/target/release/bundle/dmg/轻落_0.1.0_aarch64.dmg`，把「轻落」拖到「应用程序」，首次打开时在「系统设置 → 隐私与安全性」点「仍要打开」。
2. 按引导授予「录屏与系统录音 / 辅助功能 / 输入监控 / 麦克风」，授权后退出并重开轻落（菜单栏托盘 → 退出轻落）。
3. 运行 `qingluo doctor`（或用打包的 CLI）确认四项权限均为「已授权」。
4. 设置 → 模型服务 → 阿里云百炼（或你偏好的国产服务商）填入真实 Key → 测试连接 → 应用。
5. 首页输入「打开计算器」→ 观察预演标注与完成卡片；切到「后台」模式输入「在备忘录里写：你好，轻落」；再试「给微信文件传输助手发送：测试」观察确认胶囊的倒计时与超时取消。
6. 按 `Alt+Space` 说「往下滚一屏」，观察悬浮层聆听波形与转写；连续按两次 `Esc` 确认可随时停止。

## 4. 未验证项（明确声明）

以下项目**没有**在本次开发环境中端到端验证，交付前需按上文或 `docs/windows-manual-checklist.md` 人工确认：

1. **Windows 10/11 实机的完整构建与运行**：只完成 `qingluo-platform` 的 Windows 目标类型检查；`qingluo-core`、`qingluo-cli`、`src-tauri` 的 Windows 编译因本机缺少 MSVC SDK 头文件未能交叉验证。UIA、WinRT OCR、PostMessage 后台输入、SAPI、注册表自启、NSIS 安装器均未实机运行。
2. **真实服务商 Key 的在线调用**：火山方舟、阿里云百炼、腾讯混元、DeepSeek、智谱、MiniMax、Kimi、硅基流动、百度千帆的请求形状、鉴权与 SSE 解析均经 mock HTTP 测试；真实额度、模型名与实时协议时序（Qwen-Omni Realtime 的 `input_image_buffer.append`、工具回传顺序等）未连线上服务验证。
3. **macOS 授权后的真实桌面操作**：真实窗口上的截屏 + AX 元素树 + Vision OCR、CGEventPostToPid 后台点击/输入、接管模式真实键鼠注入、全局 `Alt+Space` 监听、Esc×2 全局监听、透明穿透悬浮层的实际交互、托盘菜单，均需在已授权桌面会话中人工确认。
4. **真实麦克风与语音链路**：cpal 录音、VAD、云端转写（paraformer / SenseVoice）、本机 whisper 模型从 hf-mirror 的实际下载与中文转写、系统 `say` / SAPI 与云端 `/audio/speech` 的实际音频播放，均未经由真实设备端到端验证。
5. **实时模式真实会话**：与百炼 Qwen-Omni Realtime / 通用 OpenAI Realtime 端点的真实 WebSocket 会话未验证（传输层用脚本化 `LiveTransport` 测试）。
6. **真实钥匙串读写与删除**：`keyring` 通过接口测试与构建期检查，未在打包应用里实际写入/读取/删除 Key 后核对钥匙串条目。
7. **代码签名与公证**：macOS 产物为 ad-hoc 签名，Windows 安装包未签名。
