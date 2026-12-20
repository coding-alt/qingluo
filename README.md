# 轻落（Qingluo）

> 为中国用户打造的桌面「语音 + 屏幕」操作助手：说一句话，或者输入一句话，轻落看着屏幕在你的应用里把事做完；也可以只教学、只标注，绝不操作。

轻落参考了开源项目 [Freefall](https://github.com/walidboulanouar/freefall) 的产品形态与设计理念（MIT 许可），用 **Tauri 2 + Rust 单内核 + React / Material 3** 独立重写，并把模型、语音、应用、指令、安全确认与界面全部换成中国用户日常真正在用的东西：通义千问、豆包、DeepSeek、混元、智谱、Kimi、MiniMax、硅基流动、文心等国产模型，微信 / 钉钉 / 飞书 / 企业微信 / WPS / B 站 / 小红书 / 支付宝等应用，默认快捷键 `Alt+Space`（避开中文输入法常用的 `Ctrl+Space`）。

> **下载安装**：[Releases](https://github.com/coding-alt/qingluo/releases) · macOS 13+（Apple Silicon）。首次打开如被系统拦截，请右键点击「轻落」选择「打开」。

![首页](docs/screenshots/01-home-light.png)

## 目录

- [功能一览](#功能一览)
- [界面预览](#界面预览)
- [快速开始](#快速开始)
- [使用指南](#使用指南)
- [命令行 CLI](#命令行-cli)
- [MCP 服务器](#mcp-服务器)
- [模型与语音服务商](#模型与语音服务商)
- [安全与隐私](#安全与隐私)
- [架构与目录](#架构与目录)
- [测试与验证](#测试与验证)
- [已知限制](#已知限制)
- [许可与致谢](#许可与致谢)

## 功能一览

| 模块 | 能力 |
| --- | --- |
| 对话式操作 | 中文自然语言任务 → 看屏幕（截图 + 界面元素树 + OCR）→ 流式规划 → 逐条执行（点击、输入、按键、滚动、拖动、打开应用）→ 回答卡片 |
| 四种运行模式 | **预演**（只标注、说计划，绝不操作）、**后台**（不移动鼠标，在目标窗口里操作）、**接管**（使用真实鼠标键盘，需在设置里显式允许）、**教学**（只讲解、只标注，拒绝一切操作命令） |
| 安全确认 | 发送消息 / 删除 / 支付·下单·转账·红包 / 输入凭据 / 修改系统设置前弹出确认胶囊，默认 30 秒倒计时，超时视为不执行；支付类用警示红色；普通点击、滚动、输入不打扰 |
| 中文瞬发指令 | 不走模型即可执行：往下滚一屏、翻页、下一个标签页、放大缩小、按 Ctrl+C、点这里、输入"…"、打开微信 / B 站 / 下载文件夹、B 站搜索 猫、再来一次 / 多一点 / 少一点、运行例程 XX… |
| 国产模型服务商 | 火山方舟·豆包、阿里云百炼·通义千问、腾讯混元、DeepSeek、智谱 GLM、MiniMax、Kimi、硅基流动、百度千帆，以及自定义 OpenAI 兼容、本机 Ollama、离线演示模型；海外服务单独折叠并提示数据出境 |
| 视觉 / 纯文本模型 | 自动识别模型是否支持视觉；选 DeepSeek 等纯文本模型时不会发送图片，改用 OCR 文字 + 元素树规划并给出提示 |
| 语音输入 | 按住说话 / 点按说话（VAD 静音自动结束）；约每 1.2 秒部分转写、地址判断、稳定尾部去重、说完前即可开工；热词表；默认 macOS 自带语音识别（Apple Speech Framework / SFSpeechRecognizer，无需 API Key），可切换云端 OpenAI 兼容转写（硅基流动 SenseVoice / 百炼等） |
| 语音播报 | 默认 Edge-TTS（免 Key，内置中文音色可选，失败自动回退系统语音）；macOS 自带系统语音（`say` 中文音色 / Windows SAPI）；可配置 OpenAI 兼容 `/audio/speech`（硅基流动 CosyVoice 等）；可关闭播报；语速可调，说话键或 Esc×2 立即打断 |
| 实时对话（Live） | 本地语音闭环：麦克风采集 + VAD 断句 → 当前语音识别（默认 Apple Speech）→ 同一套任务规划、安全闸门与执行器 → 当前语音播报（默认 Edge-TTS）；不需要百炼 Key，可连续多轮对话，说「停止 / 结束实时」结束 |
| 例程 | 把成功完成的任务「存为例程」时剔除坐标与具体输入内容；可回放步骤本地执行，不确定或失败时交回规划器；首页说「运行例程 名字」即可；支持启停、编辑、删除 |
| App 笔记与记忆 | 每个应用最多 5 条、最多 10 个应用；记忆保存长期偏好；仅在开关打开且目标应用匹配时进入提示词 |
| 历史与计时 | 所有任务与步骤落在本机 SQLite，可搜索、按日分组、查看时间线、再运行、分享、删除；六段计时日志（observe / dispatch / first_token / inference / safety / execute / feedback）可用于 `qingluo replay` |
| 悬浮伙伴「小落」 | 透明、置顶、点击穿透的悬浮层：7 种状态（待命 / 聆听中 / 思考中 / 执行中 / 等待确认 / 出错了 / 已完成）动画、对话气泡、答案卡；绘制层支持框选、圆、椭圆、线、箭头、笔迹、编号步骤、标签、答案卡、定位点 |
| 屏幕定位 | `point "描述"` / `find`：先界面元素树（AX / UIA），再 OCR（macOS Vision / Windows WinRT），支持归一化、去括号快捷键、同义词与打分；规划模型也可直接给出归一化坐标 |
| 分享卡片 | 任意已完成任务可生成精美分享图（html-to-image），含标题、结果、步骤数与耗时 |
| 隐私与数据 | 整屏 / 私有（仅指定应用，窗口关闭或切换立即停止，绝不回退整屏）；密码框不读值；密钥只在系统钥匙串；日志与错误自动脱敏；一键导出 zip（不含任何 Key）、一键删除全部数据；无遥测 |
| 本机控制服务 | 仅回环 `127.0.0.1:8765–8775`，Bearer 令牌（`control.json`，权限 600），JSON-RPC `observe / run_task / task_status / tasks / act / decide / point / stop / set_mode / confirm`，事件 WebSocket |
| MCP | stdio 与 `--http`（Bearer）两种模式，9 个工具：observe / run_task / task_status / tasks / act / decide / point / stop / set_mode |
| CLI | `qingluo run / doctor / models / notes / speech-model / mcp / replay / bench / export`，应用未运行时可在本进程独立预演 |
| 更新检查 | 读取你配置的镜像清单 JSON（版本、说明、URL、SHA-256、可选签名），只提示不自动安装；未配置时显示「当前已是最新开发版」 |
| 离线演示 | 无需 Key 的演示模型（始终只预演）+ 演示平台（不读取也不触碰真实电脑），用于体验与自动化测试 |

## 界面预览

| | |
| --- | --- |
| ![确认（暗色）](docs/screenshots/15-home-confirm-dark.png) | ![回答卡片](docs/screenshots/16-home-answer-dark.png) |
| 安全确认内嵌卡片（暗色） | 回答卡片与步骤时间线 |
| ![模型服务](docs/screenshots/05-settings-models-light.png) | ![语音设置](docs/screenshots/06-settings-voice-light.png) |
| 模型服务（国产 / 自定义 / 海外折叠） | 语音识别、播报与热词 |
| ![历史详情](docs/screenshots/03-history-detail-light.png) | ![例程](docs/screenshots/04-routines-light.png) |
| 历史详情 | 例程 |
| ![引导](docs/screenshots/12-onboarding-welcome-light.png) | ![权限引导](docs/screenshots/13-onboarding-permissions-light.png) |
| 初次引导 | 系统权限 |
| ![悬浮伙伴](docs/screenshots/19-overlay-listening.png) | ![确认胶囊](docs/screenshots/21-confirm-pill-pay-dark.png) |
| 悬浮伙伴「小落」 | 确认胶囊（支付类） |

全部 21 张截图见 [`docs/screenshots/`](docs/screenshots/)，由 Playwright 在浏览器模拟 IPC 下生成。

## 快速开始

### 环境要求

- **macOS 13+**（Apple Silicon / Intel）或 **Windows 10 1903+**（x64）
- [Rust](https://rustup.rs/) 1.80+（开发时使用 1.96）
- Node.js 20+ 与 [pnpm](https://pnpm.io/)（开发时使用 Node 22 / pnpm 10）
- `cargo install tauri-cli --version "^2"`
- 本机离线语音需要 CMake 与 libclang（macOS 已通过 `.cargo/config.toml` 指向 CommandLineTools 的 libclang；Windows 需安装 LLVM 并设置 `LIBCLANG_PATH`）

### 构建与运行

```bash
# 1. 安装前端依赖
pnpm install

# 2. 开发模式（热更新，Vite 监听 1420）
cargo tauri dev

# 3. 生产构建
#    macOS：产出 .app 与 .dmg，并用固定身份签名（推荐用脚本）
./scripts/build-macos.sh
#    Windows：产出 NSIS 安装包
cargo tauri build
```

macOS 产物位于 `src-tauri/target/release/bundle/macos/轻落.app` 与 `src-tauri/target/release/bundle/dmg/轻落_0.1.0_*.dmg`。
无 Finder 自动化权限的会话（CI、远程终端）里，DMG 打包脚本会因 AppleScript 超时失败，`scripts/build-macos.sh` 会统一用 `CI=true` 跳过 DMG 窗口排布。

**为什么要用 `scripts/build-macos.sh` 打包**：macOS 的辅助功能、屏幕录制权限都是按「代码签名」认 App 的。Tauri 默认的 ad-hoc 签名每次重新构建都会产生新的 `cdhash`，系统会把新包当成另一个 App：之前在系统设置里打开的开关不再生效、反复弹出辅助功能访问确认。脚本在打包后统一用 `identifier "com.qingluo.desktop"` + 固定的 designated requirement 重新签名，之后每次重新构建都沿用同一身份，授予一次的辅助功能/屏幕录制权限就能一直复用。从使用旧版（未固定身份）的包升级到脚本打出的第一个包时，需要做一次性的重新授权：在「系统设置 → 隐私与安全性 → 辅助功能 / 录屏与系统录音」里把「轻落」的开关关掉再重新打开（或移除后重新添加）；此后的更新不再需要。

**钥匙串为什么不会在重打包后反复要密码**：macOS 现代钥匙串条目除了 ACL 还带有分区列表（partition list），对没有 Team ID 的自签证书会按「创建它的进程的 cdhash」认人——App 每次重打包 cdhash 都会变，即使证书固定也会再次弹出钥匙串授权框。轻落把钥匙串读写交给一个独立的小助手 `qingluo-keychain-helper`：它随内核编译内嵌，首次运行时安装到 `~/Library/Application Support/com.qingluo.desktop/bin/`，用固定本机证书签名，之后重新构建 `.app` 不会替换它（源码未变时按版本复用），因此它的 cdhash 与钥匙串授权长期有效，API Key 的读取不再需要重新输入密码。该助手只通过 stdin/stdout 交换密钥，不把密钥放进命令行参数或环境变量；只有助手自身的源码改动触发版本更新时才会重新安装并要求一次新的授权。
Windows 产物位于 `src-tauri/target/release/bundle/nsis/`，在 Windows 上运行 `powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1`。

### 测试

```bash
cargo test --workspace          # 内核 + 平台 + CLI 的全部单元/集成测试（不联网、不需要任何 Key）
pnpm typecheck && pnpm build    # 前端类型检查与生产构建
(cd src-tauri && cargo check)   # Tauri 壳编译检查
```

更多脚本见 [`scripts/`](scripts/)：`verify.sh`（全量验证）、`build-macos.sh`、`build-windows.ps1`、`smoke-cli.sh`。

### 数据位置

| 平台 | 数据目录 |
| --- | --- |
| macOS | `~/Library/Application Support/com.qingluo.desktop/` |
| Windows | `%APPDATA%\com.qingluo.desktop\` |

包含 `config.json`（绝无密钥）、`qingluo.db`、`control.json`（本机控制服务端口与令牌，权限 600）、`logs/runs/*.jsonl`、`models/`（本机语音模型）。设置环境变量 `QINGLUO_DATA_DIR` 可覆盖数据目录（测试与多实例演示用）。API Key 只保存在系统钥匙串（macOS Keychain / Windows 凭据管理器），也支持用环境变量 `QINGLUO_<账号>_API_KEY`（大写）临时提供，例如 `QINGLUO_BAILIAN_API_KEY`。

## 使用指南

1. **首次启动**：6 步引导 —— 欢迎 → 系统权限（屏幕录制、辅助功能、输入监控、麦克风，可一键打开系统设置并重新检查）→ 选择国产模型并填入 Key（可跳过用演示模型）→ 说话方式与快捷键 → 数据去向披露（必须勾选同意才能用实时模式）→ 开始使用。
2. **首页**：输入任务按 Enter（Shift+Enter 换行），或点麦克风 / 按 `Alt+Space` 说话。下方是模式分段按钮与快捷指令。任务执行时可以随时「停止」或按两次 `Esc`。
3. **确认胶囊**：涉及发送、删除、支付、凭据、系统设置时，屏幕上方弹出确认胶囊（同时首页内嵌确认卡片），倒计时结束默认不执行。
4. **实时对话**：左侧导航底部的「实时」开关。使用当前语音识别与播报（默认 macOS 自带识别 + Edge-TTS），只需已同意数据披露，不再需要百炼 Key。关闭：再点一次开关、说「停止 / 结束实时」或连按两次 `Esc`。
5. **托盘**：关闭主窗口会隐藏到托盘继续待命；托盘菜单可显示主窗口、开始/结束说话、停止当前任务、退出。
6. **设置**（7 组）：模型服务、语音、通用、安全、快捷键、隐私与数据、关于。

## 命令行 CLI

可执行文件 `qingluo` 由 `crates/qingluo-cli` 构建（`cargo build -p qingluo-cli --release` 后位于 `target/release/qingluo`，或安装到 PATH）。

```bash
qingluo run "往下滚一屏"                    # 默认只预演；应用在运行时交给应用内核执行
qingluo run "给微信文件传输助手发消息…" --live --yes   # 明确允许真实操作，并自动同意确认
qingluo run "你好" --provider demo --demo-platform   # 离线演示模型 + 演示平台（不触碰真实电脑）
qingluo doctor                             # 权限、模型、语音、钥匙串、控制服务诊断（--json）
qingluo models bailian                     # 列出模型（优先向服务商拉取，失败回退内置清单）
qingluo notes list | add wechat "发送前检查收件人" | delete wechat "…"
qingluo speech-model list | install whisper:base | remove whisper:base
qingluo mcp | qingluo mcp --http 8790      # MCP 服务器（stdio 或本机 HTTP，独立运行时仅预演）
qingluo replay latest                      # 回放任务的六段计时
qingluo bench --runs 3                     # 演示模型 + 演示平台基准（总耗时 / 首事件 / 采集）
qingluo export --out ~/qingluo-export.zip  # 导出 zip（数据库、配置、日志；不含 Key）
```

> 注意：应用运行中且未指定 `--provider/--demo-platform/--standalone` 时，`run` 走本机控制服务，在桌面应用里执行并实时打印事件；否则在本进程运行内核，且**默认强制预演模式**，只有显式 `--live` 才会按当前配置模式真实操作。CLI 无法弹确认胶囊：未加 `--yes` 时确认请求一律视为拒绝。

## MCP 服务器

```json
{
  "mcpServers": {
    "qingluo": {
      "command": "qingluo",
      "args": ["mcp", "--provider", "demo", "--demo-platform"]
    }
  }
}
```

- 独立运行的 `qingluo mcp` 固定为预演模式，不会操作真实电脑；若要让 AI 客户端驱动桌面应用，请把 MCP 客户端指向运行中应用的本机控制服务（RPC 方法同名，见「本机控制服务」）。
- 工具：`observe`（状态 + 屏幕截图）、`run_task`、`task_status`、`tasks`、`act`、`decide`、`point`、`stop`、`set_mode`。`act` 与普通任务走完全相同的模式与安全闸门。
- `--http <port>` 监听 `127.0.0.1:<port>/mcp`（POST，`Authorization: Bearer <token>`），令牌取 `QINGLUO_MCP_TOKEN` 或自动生成并打印到 stderr。

## 模型与语音服务商

| 服务商 | ID | 默认接口 | 说明 |
| --- | --- | --- | --- |
| 火山方舟 · 豆包 | `volcengine` | `https://ark.cn-beijing.volces.com/api/v3` | 模型名也可填推理接入点 ID（`ep-…`） |
| 阿里云百炼 · 通义千问 | `bailian` | `https://dashscope.aliyuncs.com/compatible-mode/v1` | 一个 Key 打通规划（qwen3-vl）、转写（paraformer）、播报（CosyVoice 兼容接口）与实时（Qwen-Omni） |
| 腾讯混元 | `tencent` | `https://api.hunyuan.cloud.tencent.com/v1` | |
| DeepSeek 深度求索 | `deepseek` | `https://api.deepseek.com/v1` | 纯文本模型：自动改用 OCR + 元素树规划 |
| 智谱 GLM | `zhipu` | `https://open.bigmodel.cn/api/paas/v4` | |
| MiniMax | `minimax` | `https://api.minimaxi.com/v1` | |
| Kimi 月之暗面 | `kimi` | `https://api.moonshot.cn/v1` | |
| 硅基流动 | `siliconflow` | `https://api.siliconflow.cn/v1` | 推荐用于转写（SenseVoice）与播报（CosyVoice） |
| 百度千帆 · 文心 | `qianfan` | `https://qianfan.baidubce.com/v2` | |
| 自定义（OpenAI 兼容） | `custom` | 自行填写 | 任意 OpenAI 兼容 Chat Completions 服务，Key 可留空 |
| Ollama（本机） | `ollama` | `http://127.0.0.1:11434/v1` | 本机运行，无需 Key |
| 离线演示模型 | `demo` | — | 不需要网络与 Key，始终只预演 |
| 海外服务 | `openai` `anthropic` `gemini` `openrouter` | — | 单独折叠，选择前提示数据出境，中国大陆通常无法直连 |

所有国产服务商均使用 OpenAI 兼容协议（Chat Completions 流式 SSE、`/models`、`/audio/transcriptions`、`/audio/speech`），实时模式使用 Qwen-Omni Realtime 与通用 OpenAI Realtime 兼容协议。每个服务商都可单独填写 Base URL、模型名、额外请求头，并支持「刷新模型列表」。

## 安全与隐私

- **模式层**：预演模式绝不调用点击、输入或粘贴接口；教学模式只允许标注与讲解类命令，执行层再次检查；接管模式需要先在设置里明确允许。
- **静态拒绝**：拒绝 shell / 命令提示符 / PowerShell / 注册表 / 格式化 / 分区 / 提权 / 关闭安全软件 / 危险热键（Win+R、Ctrl+Shift+Esc 等）。
- **场景确认**：规则（中文 + 英文标签、任务意图、Enter / Ctrl+Enter / Alt+S 在发送任务下）+ 可选 LLM 风险判定，任一命中即确认；支付类优先级最高。
- **确认机制**：独立置顶确认胶囊 + 首页内嵌卡片，倒计时（默认 30 秒）超时不执行；`Esc×2` 在任何时候立即停止任务、实时模式、播报并清空标记。
- **私有模式**：只采集绑定 pid 与启动时间的目标窗口，目标消失、失配或采到其他窗口时立即停止，绝不回退整屏；密码框不读取值。
- **密钥**：只写入系统钥匙串；不写日志、不进前端持久化、不进导出文件；错误信息对 Key、Bearer、`sk-`、长十六进制、身份证号、银行卡号脱敏。
- **输入安全**：接管模式注入事件带标记，不会被误判为用户接管；中断时释放按住的键与鼠标；剪贴板粘贴会保存并恢复用户原剪贴板。
- **控制面**：仅绑定 `127.0.0.1`，Bearer 令牌常量时间比较，`control.json` 权限 600；MCP HTTP 同样仅回环并要求令牌。
- **合规**：不绕过验证码或风控，遇到时暂停交给用户；无遥测；数据可导出、可一键删除；更新只提示不自动安装。
- **演示安全**：离线演示模型始终强制预演；`--demo-platform` 使用假应用与假屏幕，不读取也不触碰真实电脑。

## 架构与目录

```
qingluo/
├── crates/
│   ├── qingluo-core/      # 纯 Rust 内核（不依赖 UI）
│   │   └── src/
│   │       ├── core.rs orchestrator.rs executor.rs planner.rs   # 任务循环、执行器、流式规划
│   │       ├── commands.rs instant.rs safety.rs grounding.rs    # 命令语法、中文瞬发、安全闸门、定位
│   │       ├── providers/                                       # 预设、OpenAI 兼容客户端、演示模型
│   │       ├── voice/                                           # 采集、VAD、STT（云端/本机/服务）、TTS、模型管理
│   │       ├── live/                                            # 实时模式协议、传输、工具
│   │       ├── routines.rs store.rs secrets.rs export.rs        # 例程、SQLite、钥匙串、导出/删除
│   │       ├── control.rs mcp.rs update.rs clock.rs redact.rs   # 控制服务、MCP、更新、计时、脱敏
│   ├── qingluo-platform/  # 平台抽象：macOS（xcap/enigo/arboard/AX/CGEvent/Vision）、Windows（xcap/enigo/arboard/UIA/WinRT/PowerShell）、Mock/Demo
│   ├── qingluo-cli/       # 命令行 qingluo
├── src-tauri/             # Tauri 2 壳：窗口、托盘、全局快捷键、单实例、开机自启、IPC 命令、事件泵
├── src/                   # React 19 + TypeScript + MUI 7 前端（Material 3 令牌）
│   ├── pages/             # Home / History / Routines / Settings / Onboarding / Overlay / Confirm
│   ├── components/        # 标题栏、导航栏、时间线、确认卡、回答卡、分享卡、麦克风按钮、快捷键录制器
│   ├── api.ts store.ts mock.ts theme.ts types.ts
├── docs/                  # 设计文档、实施计划、验收清单、Windows 手工清单、截图
├── scripts/               # 构建、验证、冒烟脚本
├── NOTICE                 # 上游 Freefall MIT 致谢
```

**关键设计**

- **单内核**：规划循环、安全闸门、例程、语音、实时、MCP 与控制服务全部在 `qingluo-core`，用 `Platform` trait 隔离系统能力；应用、CLI、MCP 共享同一套行为。单元测试使用 `MockPlatform` 与脚本化模型后端，不联网、不需要真实 Key。
- **流式逐行执行**：模型输出按行解析成命令，第一行到达后立即执行，同时继续读取后面的行；每轮刷新画面、元素树与 OCR 后进入下一步，有最大轮数 / 最大时长保护。
- **纯文本兜底**：模型不支持视觉时发送 OCR 文本 + 界面元素树，不发送图片。
- **前端**：Material 3 风格以 MUI 主题令牌实现（种子色 Google 蓝 `#0B57D0`，可选青绿 / 紫 / 橙，亮暗主题，卡片 24dp 圆角，胶囊按钮，Navigation Rail，中文系统字体栈）；`api.ts` 在非 Tauri 环境自动切到 `mock.ts`，因此可以脱离 Rust 壳在浏览器里运行与做视觉测试。
- **透明窗口**：`overlay` 全屏透明、置顶、点击穿透，绘制伙伴、气泡、屏幕标记与答案卡；`confirm` 为独立的置顶确认胶囊，由内核事件驱动显示与隐藏。

## 测试与验证

| 项目 | 命令 | 结果 |
| --- | --- | --- |
| 内核 / 平台 单元与集成测试 | `cargo test --workspace`；`(cd src-tauri && cargo test --lib)` | 164 通过，0 失败（core 150 + platform 11，另 1 个需真实模型的手工测试默认忽略）；src-tauri 3 条通过 |
| 前端类型检查与构建 | `pnpm typecheck && pnpm build` | 通过 |
| Tauri 壳编译 | `cd src-tauri && cargo check` | 通过 |
| macOS 打包 | `./scripts/build-macos.sh` | 产出 `.app`（9.0 MiB）与 `.dmg`（约 5 MiB，已挂载校验），使用固定身份 `com.qingluo.desktop` + designated requirement 做 ad-hoc 签名，重新构建后辅助功能权限可复用 |
| 打包产物启动联调 | 启动 `.app` + `qingluo doctor` + `qingluo run "往下滚一屏"` | 进程存活、控制服务 8765 响应、任务经应用以 dry-run 完成并入库 |
| Windows 交叉检查 | `cargo check --target x86_64-pc-windows-msvc -p qingluo-platform` | 通过；`qingluo-core` / `qingluo-cli` 在 macOS 上因 `ring` 需要 Windows SDK 头文件无法交叉编译，需在 Windows 实机构建（见验收清单） |
| CLI 冒烟 | `bash scripts/smoke-cli.sh` | 通过（doctor / run / notes / models / speech-model / bench / replay / export / MCP） |
| 视觉检查 | `docs/screenshots/` 21 张截图 | 无控制台错误 |

自动化测试覆盖（共 164 个，另有 1 个需本机 Whisper 模型的手工测试默认忽略）：配置默认值与往返、应用库与搜索 URL、命令语法全量、中文瞬发、安全闸门（规则 / 场景 / 优先级）、SSE 流式解析与错误脱敏、规划循环逐行执行 / 确认 / 取消 / 超时 / 纯文本模型、存储 CRUD、平台 mock、执行器与编排器（预演 / 后台 / 接管 / 教学 / 私有 / Esc×2 / 接管取消）、例程提炼与回放、语音（重采样、WAV、VAD、地址判断、部分转写去重、STT/TTS 本地 mock HTTP、打断状态机）、实时（协议解析、工具调用触发确认、帧过滤、脚本化传输）、定位打分、控制服务鉴权与 RPC、MCP stdio/HTTP、更新清单、导出不含密钥、删除全部数据。

## 已知限制

- **未使用真实 Key 访问线上服务商**：所有服务商适配器按各家公开的 OpenAI 兼容规范实现并用本地 mock HTTP 验证了请求形状、鉴权头、流式解析与错误脱敏；真实账号额度、模型名变更与各家细微差异需要你用真实 Key 在「设置 → 模型服务 → 测试连接」中确认。
- **Windows 仅完成了交叉编译检查**：`qingluo-core / qingluo-platform / qingluo-cli` 通过 `x86_64-pc-windows-msvc` 检查；Tauri 壳的 Windows 打包（NSIS）与原生功能（UIA、WinRT OCR、PostMessage 后台输入、SAPI 播报、注册表自启）需要在 Windows 10/11 实机上按 [`docs/windows-manual-checklist.md`](docs/windows-manual-checklist.md) 手工验收，本次开发环境为 macOS。
- **macOS 原生能力需要授权后人工验收**：屏幕录制、辅助功能、输入监控、麦克风权限以及真实窗口上的截图 / AX / CGEventPostToPid / Vision OCR / `say` 播报 / 全局 `Alt+Space` 监听，均已实现并编译通过，但完整的「授权 → 桌面应用内真实操作」链路无法在无头测试中自动验证，请按 [`docs/acceptance-checklist.md`](docs/acceptance-checklist.md) 中标记为「需实机手工」的项目确认。
- **本机离线语音模型**：whisper.cpp 已编译进内核（`local-whisper` 特性）；模型下载与 SHA-256 校验逻辑用本地 mock 服务测试，但本次未实际从 hf-mirror 下载 60–190 MB 的模型文件跑一次真实中文转写，请在「设置 → 语音」或 `qingluo speech-model install whisper:base` 后实测。
- **实时模式**：Qwen-Omni Realtime 与通用 OpenAI Realtime 兼容协议的事件格式按官方文档实现并用脚本化传输测试；真实云端会话（VAD 调参、Qwen 图像缓冲与工具回传的时序差异）需要用真实百炼 Key 实测。
- **应用未做公证**：macOS 包用固定身份的 ad-hoc 签名（见「构建与运行」），首次打开仍需在「系统设置 → 隐私与安全性」允许，辅助功能 / 屏幕录制授权一次后，后续重新构建可复用；API Key 的钥匙串条目由稳定身份的 `qingluo-keychain-helper` 创建，重打包后同样无需再次授权（仅助手源码更新时需一次）。Windows 安装包未做代码签名，可能出现 SmartScreen 提示。
- **定位映射**：悬浮层按「采集最长边 = 1280」估算截图坐标到屏幕逻辑坐标的换算；多显示器、非主屏缩放或修改 `captureMaxEdge` 时以主显示器为准。

## 许可与致谢

轻落以 MIT 许可发布。产品形态与设计理念参考 [Freefall](https://github.com/walidboulanouar/freefall)（MIT），完整致谢见 [`NOTICE`](NOTICE)。界面与内核为独立实现，所有中文文案、国产服务商预设与中国化功能均为本项目原创。
