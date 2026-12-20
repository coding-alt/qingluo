# 语音本机优先 + 实时对话改造 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 修复长按说话布局跳动；ASR 改为默认 Apple Speech Framework + 可配置 API；TTS 改为默认 Edge-TTS（可选音色）+ macOS 自带 + 可配置 API；实时对话改为本地语音闭环，不再依赖百炼 Key。

**Architecture:** 语音能力仍集中在 `crates/qingluo-core`：新增 Objective-C 桥接调用 macOS `Speech` 框架，新增纯 Rust 的 Edge-TTS WebSocket 客户端，重写 `live` 模块为 VAD 断句 → ASR → 现有任务规划/执行链路 → TTS 的顺序循环。Tauri 壳只负责接线与语音目录查询，React 前端更新设置页并把聆听/实时状态改为不占布局的固定浮条。

**Tech Stack:** Rust, tokio, tokio-tungstenite, reqwest, rodio, cc (ObjC 编译), Objective-C + Speech/AVFoundation 框架, Tauri 2, React + MUI.

**Spec:** `docs/superpowers/specs/2026-12-19-voice-macos-edge-tts-live-design.md`

## Global Constraints

- 工作区不是 git 仓库：不要执行 `git commit`/分支操作，每步后直接进入下一步（验证仍必须执行）。
- ASR 只有两种模式：默认 `apple`（Apple Speech Framework）、`cloud`（OpenAI 兼容 API）。旧值 `local`/`server` 必须反序列化为 `apple`。
- TTS 只有四种引擎：默认 `edge`、`mac`（旧值 `system` 的别名）、`cloud`、`off`。
- 默认 TTS 音色：`zh-CN-XiaoxiaoNeural`；Edge 音色选择可选；MAC 音色默认空字符串（自动中文音色）。
- 实时模式不得再检查百炼 Key，也不得因 Apple/本机 ASR 被禁用。
- 不把上一轮对话注入规划提示词；实时模式每句独立提交任务。
- 所有面向用户的错误信息使用简体中文，并给出可操作指引。
- 改动完成后运行 `cargo test --workspace`、`pnpm typecheck`、`pnpm build`、`(cd src-tauri && cargo check)`。

## Review Focus

- 旧配置迁移：旧 `system` TTS 配置里的云端音色串（如 `FunAudioLLM/CosyVoice2-0.5B:alex`）绝不能传给 `say`；旧 `local`/`server` STT 映射为 Apple；旧 `live` 多余字段被忽略且整份配置不被重置为默认值。→ Task 2/3 配置迁移测试。
- Apple 语音识别授权：首次 `start_talk`/`start_live` 必须在录音前异步完成授权，被拒绝/on-device 不可用时要重试并返回可操作错误，不能挂死主线程或丢第一句。→ Task 2 桥接测试 + preflight 测试（桥接真机行为手工验证）。
- Edge-TTS 断网/取消/畸形帧：合成失败且未取消时回退系统语音；`stop()` 能中断连接/播放；短于 2 字节或头长度越界的二进制帧不得 panic。→ Task 3 测试。
- 实时循环异常路径：任务提交失败、非致命转写错误、等待屏幕确认、停止词、停止开关/Esc 取消；不得卡在 `liveActive`、不得重复提交任务、处理/播报期间不把扬声器声音当新输入。→ Task 4 测试。
- 长按说话：聆听浮条不占文档流，主页面任何条件下不因 `talking`/`liveActive` 改变输入卡片位置。→ Task 1 实现检查 + 手工验证。

---

### Task 1: 修复长按说话时的布局跳动

**Files:**
- Create: `src/components/VoiceDock.tsx`
- Modify: `src/pages/MainApp.tsx`（`<main>` 加 `position: "relative"` 并渲染 `<VoiceDock />`）
- Modify: `src/pages/Home.tsx`（删除 `TalkBanner`、`LiveBanner` 函数与渲染，清理不再使用的 import）
- Test: `pnpm typecheck && pnpm build`（前端无单元测试设施）

**Interfaces:**
- Produces: `export function VoiceDock()`，无 props，从 `useApp` 读取 `talking/partial/config/liveActive/liveState/stopTalk/stopLive`。
- Consumes: store 既有字段，不改 store。

- [ ] **Step 1: 创建 `src/components/VoiceDock.tsx`**

行为：
- `if (!talking && !liveActive) return null;`
- 外层 `Box role="status" aria-live="polite"`：`position: "absolute", left: "50%", bottom: 24, transform: "translateX(-50%)", zIndex: 20, maxWidth: "min(720px, calc(100% - 48px))", width: "max-content"`，卡片样式 `borderRadius: "16px", px: 2, py: 1.5, bgcolor: t.surfaceContainerHigh, border: 1px solid t.outlineVariant, boxShadow`。浮条不插入文档流。
- `talking` 时显示：`MicButton size="small"`（不要新开实例也行，用图标即可；为避免误触，优先用 `GraphicEqRoundedIcon`）、标题 `正在聆听…{config?.talkStyle === "hold" ? "松开即可发送" : "停顿后自动结束"}`、转写文本 `partial || "请说话，例如：小落，往下滚一屏"`、`Button`「完成」调用 `stopTalk`。
- `liveActive` 时显示：实时状态文案表 `{ connecting: "正在连接…", listening: "我在听，请直接说话", transcript: "实时转写", thinking: "正在思考…", speaking: "小落正在说话", tool: "正在处理…", error: "出错了" }`，`liveState.detail`（transcript 时加引号），`Button color="error"`「结束实时」调用 `stopLive`。
- 同时都活跃时优先展示 talking 一行、live 一行（简单纵向排列）。

- [ ] **Step 2: 调整 `MainApp.tsx` 与 `Home.tsx`**

- `MainApp.tsx` 中 `<Box component="main" ...>` 增加 `position: "relative"`，内部末尾渲染 `<VoiceDock />`。
- `Home.tsx` 删除 `LiveBanner`、`TalkBanner` 定义和 `{liveActive && <LiveBanner />}`、`{talking && <TalkBanner />}` 两行；保留其他逻辑；清理未用 import。

- [ ] **Step 3: 验证**

Run: `pnpm typecheck && pnpm build`
Expected: 类型检查与构建通过。

---

### Task 2: ASR 配置收敛与 Apple Speech Framework 桥接

**Files:**
- Modify: `crates/qingluo-core/src/config.rs`
- Modify: `crates/qingluo-core/src/voice/mod.rs`
- Modify: `crates/qingluo-core/src/voice/stt.rs`
- Create: `crates/qingluo-core/src/voice/apple_speech.rs`
- Create: `crates/qingluo-core/src/voice/apple_speech.m`
- Create: `crates/qingluo-core/build.rs`
- Modify: `crates/qingluo-core/Cargo.toml`（`[build-dependencies] cc = "1"`）
- Modify: `src-tauri/Info.plist`
- Modify: `crates/qingluo-core/src/voice/audio.rs`（如需要暴露 `RecorderHandle` 已 pub）
- Modify: `crates/qingluo-cli/src/main.rs`（STT 诊断文案/枚举引用）

**Interfaces:**
- Produces:
  - `SttEngine::{Apple, Cloud}`；`SttConfig::default().engine == SttEngine::Apple`。
  - trait `SttEngine` 新增默认方法：`fn partial_interval_ms(&self) -> u64 { 1200 }`、`fn preflight(&self) -> Result<(), String> { Ok(()) }`、`fn is_fatal_error(&self, _msg: &str) -> bool { false }`。
  - `apple_speech::AppleSpeechStt::new(language: &str) -> Result<Self, String>`，实现 `SttEngine`：`id()=="apple"`、`label()=="macOS 语音识别"`、`partial_interval_ms()==2000`。
  - `pub fn locale_for_language(language: &str) -> String`：`zh*`/`auto`/空 → `"zh-CN"`；`en*` → `"en-US"`；其他 → 原样（含 `-` 直接使用，否则补 `-` 后默认 `zh-CN` 仅对空）。
  - ObjC C 接口（`apple_speech.m`，UTF-8，返回 0 成功 / -1 失败，错误串 malloc 由 `ql_speech_free` 释放）：
    - `int32_t ql_speech_authorize(int64_t timeout_ms, char **err);`
    - `int32_t ql_speech_is_available(const char *locale);`
    - `int32_t ql_speech_transcribe_file(const char *path, const char *locale, int64_t timeout_ms, char **out_text, char **err);`
    - `void ql_speech_free(char *ptr);`
- Consumes: 现有 `voice/mod.rs::run_talk_session`、`start_talk`、`AudioInput::start`。

- [ ] **Step 1: 改配置枚举与默认值**

`config.rs`：
```rust
pub enum SttEngine { #[default] #[serde(alias = "local", alias = "server")] Apple, Cloud }
```
`SttConfig::default().engine = SttEngine::Apple`。删除 `build_stt` 的 `Local`/`Server` 分支；`SttEngineKind::Apple` 在 macOS 返回 `AppleSpeechStt`，其他平台返回错误「当前系统不支持 macOS 语音识别（Apple Speech）。请到「设置 → 语音」切换为「可配置 API」。」。暂时保留 `voice::is_local_stt` 返回 `false` 以免 Task 4 之前 live 模块编译失败（Task 4 删除该函数与引用）。CLI 中 `SttEngine::Local | Server` 引用改为 `SttEngine::Apple`，doctor 文案「macOS 自带语音识别（无需 Key）」/云端「API Key：…」；删除本机模型提示行。

- [ ] **Step 2: 写配置迁移单测并验证失败**

在 `config.rs` tests 增加：`legacy_stt_engines_deserialize_as_apple`（分别反序列化 `SttConfig` JSON `{"engine":"local"}`、`{"engine":"server"}` 为 `Apple`，`{"engine":"cloud"}` 为 `Cloud`）；更新默认值测试断言 `c.stt.engine == SttEngine::Apple`。
Run: `cargo test -p qingluo-core config::tests::legacy_stt_engines_deserialize_as_apple`
Expected: 编译失败/测试失败（新枚举尚未实现）。

- [ ] **Step 3: 实现 ObjC 桥接与 Rust 封装**

`crates/qingluo-core/build.rs`：
```rust
fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=src/voice/apple_speech.m");
        cc::Build::new().file("src/voice/apple_speech.m").flag("-fobjc-arc").flag("-fmodules").compile("qingluo_apple_speech");
        println!("cargo:rustc-link-lib=framework=Speech");
        println!("cargo:rustc-link-lib=framework=AVFoundation");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
}
```
`apple_speech.m` 行为：
- `ql_speech_authorize`：`SFSpeechRecognizer authorizationStatus`；未决定时调用 `requestAuthorization:` 并用 `dispatch_semaphore_wait` 等待（超时返回 -1 中文错误）；已授权返回 0；拒绝/受限返回 -1 并提示「语音识别权限被拒绝，请到「系统设置 → 隐私与安全性 → 语音识别」开启「轻落」的开关。」。
- `ql_speech_is_available`：`[[SFSpeechRecognizer alloc] initWithLocale:...]` 非空且 `isAvailable`（主线程无关）返回 1，否则 0。
- `ql_speech_transcribe_file`：`@autoreleasepool`；创建 `SFSpeechURLRecognitionRequest`，`shouldReportPartialResults = NO`，`taskHint = SFSpeechRecognitionTaskHintDictation`；内部辅助 `run_once(on_device, timeout_ms)` 用信号量等待 `recognitionTaskWithRequest:resultHandler:` 的 `result.isFinal` 或 `error`，超时 `cancel` 并返回 -1「语音识别超时，请重试。」；若识别器支持 `supportsOnDeviceRecognition`（`@available(macOS 10.15, *)`）先设 `requiresOnDeviceRecognition = YES` 尝试，失败且不是授权错误则用同一请求副本（`requiresOnDeviceRecognition = NO`）重试一次，返回成功文本或最终错误（英文错误原样保留前缀，Rust 侧包装中文）。
- 所有 C 入口用 `strdup` 返回错误/文本；`ql_speech_free` 调 `free`。
- `apple_speech.rs`：`extern "C"` 声明 + `use std::os::raw::{c_char, c_int}`；`AppleSpeechStt { locale: String }`。`preflight()` 调 `ql_speech_authorize(120_000, &mut err)`（调用方在 `spawn_blocking`）；`transcribe()` 把 WAV 写临时文件 `std::env::temp_dir().join(format!("qingluo-stt-{}.wav", Uuid::new_v4()))`，`spawn_blocking` 调 `ql_speech_transcribe_file(..., 60_000, ...)`，无论成败删除临时文件，返回文本；`is_fatal_error` 当错误含「授权」「不可用」「不支持」返回 true。仅 `#[cfg(target_os = "macos")]` 编译桥接 extern；其他平台 `AppleSpeechStt::new` 返回错误。
- `Info.plist` 增加：
```xml
<key>NSSpeechRecognitionUsageDescription</key>
<string>轻落需要使用系统语音识别来把你的语音指令转写为文字。</string>
```
- `voice/mod.rs` 在所有平台声明 `pub mod apple_speech;`；`apple_speech.rs` 在 `cfg(target_os = "macos")` 下调用桥接，其他平台 `AppleSpeechStt::new` 直接返回不支持错误，确保 `build_stt` 在所有平台可编译。`run_talk_session` 中 partial 间隔：`let interval = if timings.partial_interval_ms == 0 { 0 } else { stt.partial_interval_ms() };` 传给 `VoiceSession::new(style, interval)`。

- [ ] **Step 4: 在开始录音前异步 preflight**

`voice/mod.rs::start_talk`：
- 先 `if self.is_live_active() { self.stop_live(); }`。
- 建 `RecorderSlot = Arc<Mutex<Option<audio::RecorderHandle>>>`，`stop_audio` 闭包为 `move || { if let Some(r) = slot.lock().unwrap().take() { r.stop(); } }`。
- 创建 channel `(tx, rx)`；**不**在 `start_talk` 内同步 `AudioInput::start`。在 spawn 的 async 任务里：
  1. `tokio::task::spawn_blocking({ let stt = stt.clone(); move || stt.preflight() }).await`；失败时清 `core.talk`、发 `TalkState{listening:false,partial:""}`、若有 notice（level "error"）并 `set_companion(Idle)`，返回。
  2. 若 `handle.cancel.is_cancelled()` 返回；若 `handle.finish.is_cancelled()` 则不启动录音，继续走 `run_talk_session`（立即结束）。
  3. `AudioInput::start` 成功后把 recorder 存入 `slot`；失败时同样报错清理返回。
  4. 调 `run_talk_session(core, stt, cfg, style, rx, handle, timings).await`。
- 在 `stt.rs` tests 增加 `default_stt_extensions_are_safe`（`OpenAiCompatStt::partial_interval_ms()==1200`、`preflight().is_ok()`、`is_fatal_error("x")==false`）与 `locale_for_language_maps_chinese_and_english`（apple_speech 的纯函数测试，仅 macOS 编译）。

- [ ] **Step 5: 验证**

Run: `cargo test -p qingluo-core`（若本机无 Xcode CLT ObjC 编译失败，检查 `cc` 能找到 clang 与框架）
Expected: 全部通过（桥接真实授权不在单测中调用）。
手工（记录在最终汇报）：首次按语音按钮触发系统语音识别授权弹窗，授权后识别中文。

---

### Task 3: TTS 引擎三分法、Edge-TTS 与语音目录

**Files:**
- Modify: `crates/qingluo-core/src/config.rs`
- Modify: `crates/qingluo-core/src/voice/tts.rs`
- Create: `crates/qingluo-core/src/voice/edge_tts.rs`
- Modify: `crates/qingluo-core/src/voice/mod.rs`（`pub mod edge_tts;`）
- Modify: `crates/qingluo-core/src/core.rs`（`set_config` 调用 `normalize`）
- Modify: `crates/qingluo-core/src/state.rs`（`refresh_tts` 错误兜底保持可用）
- Modify: `src-tauri/src/commands.rs`（新增 `voice_catalog`，更新 `tts_preview` 文案）
- Modify: `src-tauri/src/lib.rs`（注册 `voice_catalog`）
- Modify: `crates/qingluo-cli/src/main.rs`（TTS 诊断文案）

**Interfaces:**
- Produces:
  - `TtsEngine::{Edge (default), Mac(alias "system"), Cloud, Off}`。
  - `TtsConfig` 新增 `edge_voice: String`、`mac_voice: String`；原 `voice` 保持为云端 API 音色；`TtsConfig::normalize(&mut self)`；`AppConfig::normalize(&mut self)`。
  - `edge_tts::{DEFAULT_EDGE_VOICE, EdgeVoice, edge_voices() -> Vec<EdgeVoice>, EdgeTts::new(voice: &str, speed: f32) -> Self}`，`EdgeTts` 实现 `TtsEngine`。
  - 纯函数：`gec_token(unix_secs: i64) -> String`、`edge_ws_url(unix_secs: i64, connection_id: &str) -> String`、`escape_ssml(&str) -> String`、`rate_percent(f32) -> String`、`build_speech_config() -> String`、`build_ssml(voice, speed, text) -> String`、`extract_audio_payload(&[u8]) -> Option<&[u8]>`。
  - `tts::{SystemVoice, list_system_voices() -> Vec<SystemVoice>, parse_say_voices(&str) -> Vec<SystemVoice>}`，`SystemVoice { pub id: String, pub name: String, pub lang: String }` 派生 `Serialize`。
  - Tauri `voice_catalog() -> VoiceCatalog { edge: Vec<EdgeVoice>, system: Vec<SystemVoice> }`（camelCase）。
- Consumes: `voice/mod.rs` 既有 `SttEngine`、`build_tts` 调用点，`state.rs`、`commands.rs`。

- [ ] **Step 1: 配置与迁移测试（先失败）**

- `TtsEngine` 按 Interfaces 修改；`TtsConfig` 增加字段，default：`engine: Edge, enabled: true, edge_voice: DEFAULT_EDGE_VOICE, mac_voice: "", voice: "FunAudioLLM/CosyVoice2-0.5B:alex"`。
- `TtsConfig::normalize`：`self.enabled = self.engine != TtsEngine::Off`；`edge_voice` 为空则填默认；若 `engine == Mac && mac_voice.trim().is_empty() && !voice.trim().is_empty() && !voice.contains(':')` 则 `mac_voice = voice.clone()`。
- `AppConfig::load_or_default` 读取后调用 `c.normalize()`；`CoreInner::set_config` 在 `validate` 后调用 `cfg.normalize()`。
- 测试：`legacy_tts_system_migrates_to_mac_without_cloud_voice`（JSON `{"engine":"system","enabled":false,"voice":"FunAudioLLM/CosyVoice2-0.5B:alex"}` → `engine==Mac`、`enabled==true`、`mac_voice==""`、`voice` 保留）；`legacy_system_custom_voice_moves_to_mac`（`voice:"Tingting"` → `mac_voice=="Tingting"`）；`tts_off_stays_disabled`；更新默认值测试 `engine==Edge`、`enabled==true`、`edge_voice==zh-CN-XiaoxiaoNeural`。
- 更新旧测试 `build_tts_validates_engine_choices`：`Edge` 在无 Key 下可构建；`Mac` 名称为「系统语音」；`Cloud` 仍要求 Key（provider siliconflow）。

- [ ] **Step 2: 运行测试确认失败**

Run: `cargo test -p qingluo-core config::tests::legacy_tts_system_migrates_to_mac_without_cloud_voice`
Expected: FAIL（字段/枚举未实现）。

- [ ] **Step 3: 实现 Edge-TTS 与系统音色目录**

`edge_tts.rs`（常量与算法）：
- 常量：`TRUSTED_CLIENT_TOKEN = "6A5AA1D4EAFF4E9FB37E23D68491D6F4"`、`CHROMIUM_FULL_VERSION = "143.0.3650.75"`、`EDGE_WSS = "wss://speech.platform.bing.com/consumer/speech/synthesize/readaloud/edge/v1"`、`OUTPUT_FORMAT = "audio-24khz-48kbitrate-mono-mp3"`。
- `gec_token(now)`：`ticks = ((now + 11_644_473_600) / 300) * 300 * 10_000_000`，`SHA256(format!("{ticks}{TRUSTED_CLIENT_TOKEN}"))` 大写 hex（`sha2`/`hex` 已是依赖）。
- `edge_ws_url(now, conn_id)`：query `TrustedClientToken`、`Sec-MS-GEC`、`Sec-MS-GEC-Version=1-{CHROMIUM_FULL_VERSION}`、`ConnectionId`。
- `escape_ssml`：`& < > " '` 转实体；`rate_percent(speed)`：`round((speed.clamp(0.5,2.0)-1.0)*100)`，正数 `+N%`、负数 `-N%`、0 `+0%`；`build_ssml` 模板 `<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='en-US'><voice name='{voice}'><prosody pitch='+0Hz' rate='{rate}' volume='+0%'>{escaped}</prosody></voice></speak>`。
- 请求头：`User-Agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{ver} Safari/537.36 Edg/{ver}`、`Accept-Encoding: gzip, deflate, br`、`Accept-Language: en-US,en;q=0.9`。
- 发送两帧文本：`X-Timestamp:{ts}\r\nContent-Type:application/json; charset=utf-8\r\nPath:speech.config\r\n\r\n{config}` 与 `X-RequestId:{rid}\r\nContent-Type:application/ssml+xml\r\nX-Timestamp:{ts}\r\nPath:ssml\r\n\r\n{ssml}`（`ts` 形如 `Mon Jan 01 2024 00:00:00 GMT+0000 (Coordinated Universal Time)` 可简化为 RFC 风格字符串，只需非空一致）。
- 接收循环 `tokio::select!` 监听 `cancel.cancelled()` 与 `ws.next()`；`Message::Binary(b)` 调 `extract_audio_payload` 累积；`Message::Text(t)` 含 `Path:turn.end` 结束；关闭/异常且未取消时回退。`extract_audio_payload`：长度 <2 返回 None，`hlen = u16::from_be_bytes([b[0],b[1]])`，`2 + hlen > b.len()` 返回 None，返回 `&b[2+hlen..]`（空切片也返回 Some 由调用方过滤）。
- `EdgeTts { voice, speed, interrupt: Arc<AtomicBool>, endpoint: String, fallback: Option<Arc<dyn TtsEngine>> }`；`new`：voice 空则默认；`endpoint = EDGE_WSS`（测试可 `#[cfg(test)] with_endpoint`）；macOS 上 `fallback = Some(Arc::new(SystemTts::new(None, speed)))`，其他平台 None。`speak`：清 interrupt，连接/发送/接收在错误且未取消时 `eprintln!` 并调用 fallback.speak；成功后 `play_mp3_blocking`（改成 `pub(crate)`）。`stop` 设 interrupt。
- 内置音色表（至少 8 个）：`zh-CN-XiaoxiaoNeural`（晓晓 · 温暖女声）、`zh-CN-XiaoyiNeural`（晓伊 · 活泼女声）、`zh-CN-YunxiNeural`（云希 · 阳光男声）、`zh-CN-YunjianNeural`（云健 · 沉稳男声）、`zh-CN-YunyangNeural`（云扬 · 专业播报）、`zh-CN-XiaochenNeural`（晓辰 · 自然女声）、`zh-HK-HiuMaanNeural`（粤语 · 曉曼）、`zh-TW-HsiaoChenNeural`（国语 · 曉臻）。`EdgeVoice { id, label, note }` 派生 `Serialize`。

`tts.rs`：
- `build_tts`：`Edge => EdgeTts::new(&cfg.edge_voice, cfg.speed)`；`Mac => SystemTts::new(Some(cfg.mac_voice.clone()), cfg.speed)`；`Cloud` 用 `cfg.voice`；`Off` 原错误。
- `parse_say_voices(output)`：逐行 `trim`，跳过空行，按空白拆分：第一列 `id`，找到以 `zh_`/`zh-` 开头的列作为 `lang`，`#` 之后为 `name`（无 `#` 用 id）。`list_system_voices()` macOS 运行 `say -v ?` 解析并只保留 `lang.starts_with("zh")`；其他平台/失败返回空 Vec。

`commands.rs`：`#[derive(Serialize)] #[serde(rename_all="camelCase")] pub struct VoiceCatalog { edge: Vec<EdgeVoice>, system: Vec<SystemVoice> }`；`#[tauri::command] pub fn voice_catalog() -> VoiceCatalog` 返回 `edge_voices()` 与 `list_system_voices()`；`tts_preview` Off 错误文案改为「请先在「语音」里选择播报方式（Edge-TTS、macOS 自带或可配置 API），再试听。」；`lib.rs` 注册 `commands::voice_catalog`。

- [ ] **Step 4: Edge-TTS 单测**

在 `edge_tts.rs` tests 增加：
- `gec_token_is_stable_inside_five_minute_bucket_and_uppercase_hex`（固定时间，两个同桶时间相等，跨桶不同，长度 64 且全大写十六进制）。
- `edge_ws_url_contains_required_query`（含 `TrustedClientToken`、`Sec-MS-GEC=`、`Sec-MS-GEC-Version=1-`、`ConnectionId=`）。
- `ssml_escapes_text_and_formats_rate`（`a & <b> "c" 'd'` 全部转义；rate 1.0/1.3/0.8）。
- `extract_audio_payload_handles_bad_frames`（短帧、越界头返回 None；正常帧返回音频切片）。
- `parse_say_voices_filters_chinese`（样例 `"Tingting             zh_CN    # 婷婷\nAlex                 en_US    # Alex\n"` → 1 项 `id=Tingting, name=婷婷, lang=zh_CN`）。
- `edge_tts_falls_back_to_system_when_unreachable`（`#[cfg(target_os="macos")]`；用 `with_endpoint("ws://127.0.0.1:1")` + 注入 FakeTts 回退，断言 FakeTts 收到文本；token 提前取消时不回退）。
- `#[tokio::test] #[ignore] async fn edge_tts_real_synthesis_smoke`：调用真实 `EdgeTts::new("zh-CN-XiaoxiaoNeural",1.0)` 合成短句（手工在网络可用时运行，确认无 403）。

- [ ] **Step 5: 验证**

Run: `cargo test -p qingluo-core voice::tts voice::edge_tts config::tests` 与 `cargo test -p qingluo-core`
Expected: PASS。

---

### Task 4: 实时对话模式改为本地语音闭环

**Files:**
- Modify: `crates/qingluo-core/src/config.rs`（`LiveConfig` 精简；删除 `LiveKind`）
- Delete: `crates/qingluo-core/src/live/realtime.rs`、`crates/qingluo-core/src/live/tools.rs`
- Rewrite: `crates/qingluo-core/src/live/mod.rs`
- Modify: `crates/qingluo-core/src/core.rs`（`CoreHooks`；`stop_live` 相关）
- Modify: `crates/qingluo-core/src/voice/mod.rs`（删除 `is_local_stt`；`start_talk` 停 live 已加）
- Modify: `crates/qingluo-core/src/state.rs`（移除 `LiveAudioPlayer`，新增 `is_speaking` hook）
- Modify: `crates/qingluo-core/src/export.rs`（移除 `cfg.live.key_account()`）
- Modify: `src-tauri/src/lib.rs`、`src-tauri/src/commands.rs`（移除 `live_audio` 相关字段与调用）
- Modify: `crates/qingluo-cli/src/main.rs`（live JSON/诊断）
- Modify: `crates/qingluo-core/src/voice/stt.rs` 或 tests 视需要

**Interfaces:**
- Produces:
  - `LiveConfig { pub silence_ms: u32 }`，default `silence_ms = 800`；未知字段忽略。
  - `live::{LiveHandle { cancel: CancellationToken, stop_audio: Arc<dyn Fn() + Send + Sync> }, STOP_PHRASES, is_stop_phrase(text: &str) -> bool, SegmentEvent::{SpeechStart, Utterance(Vec<f32>)}, LiveSegmenter::new(silence_ms: u32), LiveSegmenter::push(&mut self, chunk: &[f32]) -> Option<SegmentEvent>, LiveSegmenter::reset(&mut self), run_live_loop(core, stt, stt_cfg, live_cfg, rx, cancel) -> Result<(), String>}`。
  - `CoreHooks`：删除 `live_audio`，新增 `is_speaking: Option<Arc<dyn Fn() -> bool + Send + Sync>>`。
  - `run_live_loop` 行为：VAD 断句（`Vad::new(0.018, silence_ms)`，说话中静音达到 `silence_ms` 产出 `Utterance`；说话前保留最多 0.5 s 预卷；单句超过 30 s 强制切句）；`SpeechStart` 只发一次。
- Consumes: `voice::build_stt`、`voice::encode_wav`、`voice::normalize_transcript`、`SttEngine::{transcribe, is_fatal_error}`、`CoreInner::{subscribe, submit_task, stop_task, emit, config, hooks, is_live_active}`。

- [ ] **Step 1: 写失败测试（段句器、停止词、循环）**

`live/mod.rs` tests：
- `segmenter_emits_speech_start_and_utterance_after_silence`：30 块 20ms 响度 0.2 音频 → 出现过 `SpeechStart`；再喂 45 块 20ms 静音（800ms 阈值）→ 得到 `Utterance(samples)` 且 len > 0；再喂静音无事件。
- `segmenter_ignores_short_clicks_and_caps_long_utterance`：单块响度不计 SpeechStart；持续响度超过 30s 样本上限强制返回 Utterance 后重置。
- `stop_phrases_are_recognized`：`"停止"`、`"小落，结束实时。"`、`"退出实时"`、`"停止对话"` 为 true；`"停止播放音乐"` 等为 false（用精确归一化匹配或包含停止词规则：`normalize_transcript` 后等于 STOP_PHRASES 任一项，或去掉「小落/轻落/你好」前后缀后等于；不要在长命令里误触发）。
- `live_loop_submits_tasks_and_ends_on_stop_phrase`（tokio 测试）：用 `test_core_with(Mode::DryRun, ScriptedBackend::new(vec![vec!["done \"好的\"".into()], vec!["done \"第二句\"".into()]]), |c| { c.tts.engine = TtsEngine::Off; })`；`FakeStt` 依次返回 `"打开微信"`、`"往下滚一屏"`、`"停止"`；channel 喂 25 块响度 0.2（0.5s）+ 45 块静音，等待第一个 task 创建/结束与 `LiveState transcript` 事件；再喂第二句与第三句；断言循环返回 `Ok(())`，任务提示分别为两句且不重复。测试用 `LiveConfig { silence_ms: 200 }` 缩短等待。
- `live_loop_transient_stt_error_keeps_listening_and_fatal_ends`：FakeStt 第一次返回 Err("网络")（`is_fatal_error=false`）→ 有 notice 且循环继续处理下一句；第二次返回 Err("语音识别授权被拒绝") 且 `is_fatal_error=true` → 返回 Err 包含授权。
- `live_loop_waits_for_speaking_hook`：设置 `hooks.speak` 置位 AtomicBool、`is_speaking` 读取；TaskFinished 前 `Speak` 触发；用脚本化 Planner `say "你好"`，断言发出 `LiveState speaking` 且循环等 AtomicBool 清零后才回到 listening；`tts.engine=Off` 时不发 speaking 状态。

Run: `cargo test -p qingluo-core live::tests`
Expected: FAIL（模块旧实现/未实现）。

- [ ] **Step 2: 配置与 CoreHooks 清理**

- `config.rs`：删除 `LiveKind` 与 `default_endpoint` 相关（若在其他文件引用一并删）；`LiveConfig` 仅 `silence_ms: u32`，Default 800；删除 `LiveConfig::key_account`。测试 `legacy_live_config_ignores_realtime_fields_and_keeps_silence`：JSON `{"kind":"qwen","endpoint":"wss://x","model":"m","keyAccount":"bailian","speak":true,"silenceMs":650}` 反序列化为 `silence_ms==650`；默认 800。
- `core.rs` `CoreHooks` 删除 `live_audio`，加 `is_speaking`；`handle_escape` 保留 `stop_live` 与 `stop_speaking`。
- `state.rs`：删除 `LiveAudioPlayer` 与 `AppState.live_audio`；hook 增加 `let tts_speak = tts.clone(); is_speaking: Some(Arc::new(move || tts_speak.is_speaking()))`；`refresh_tts` 保持不变。
- `export.rs`：密钥账号列表去掉 `cfg.live.key_account()`。
- `commands.rs` / `lib.rs`：去掉 `state.live_audio.stop()`；`stop_task`、`stop_live`、`delete_all_data`、`lib.rs` setup 中相关变量删除。
- `voice/mod.rs`：删除 `is_local_stt`。
- CLI：`live` 诊断 JSON 改为 `{"available": cfg.disclosure_accepted_at.is_some(), "transcription": format!("{:?}", cfg.stt.engine)}`，打印实时模式为「本地语音对话（使用当前语音识别与播报；数据披露：…）」。

- [ ] **Step 3: 实现分句器与 `run_live_loop`**

`LiveSegmenter`：
- 字段：`vad: Vad`、`samples: Vec<f32>`、`preroll: VecDeque<f32>`、`speech_seen: bool`、`max_samples = TARGET_RATE as usize * 30`。
- `push(chunk)`：把 chunk 交给 `vad.push`；未进入说话时把 chunk 追加到 `preroll` 并保留末尾 `TARGET_RATE/2` 个样本；`SpeechStart` 时 `speech_seen=true`，`samples = preroll` 内容 + chunk，返回 `Some(SpeechStart)`；说话中 `Speech` 把 chunk 追加 `samples`，若 `samples.len() >= max_samples` 则返回 `Some(Utterance(take))` 并 reset；`SpeechEnd` 时 `speech_seen=false`，返回 `Some(Utterance(take(samples)))` 并 reset（保留空 preroll）。
- `reset()`：清空 samples/preroll/vad.reset()/speech_seen=false。

`run_live_loop`：
1. `let mut seg = LiveSegmenter::new(live_cfg.silence_ms);`
2. 外层 `loop { tokio::select! { biased; _ = cancel.cancelled() => return Ok(()), chunk = rx.recv() => { let Some(chunk) = chunk else { return Err("麦克风已停止，实时对话结束。".into()); }; if let Some(SegmentEvent::Utterance(wav_samples)) = seg.push(&chunk) { /* 处理一句 */ } } } }`。
3. 处理一句：
   - `let wav = encode_wav(&wav_samples, TARGET_RATE);`
   - `tokio::select!` 取消 vs `stt.transcribe(&wav, TARGET_RATE, &stt_cfg.language, &stt_cfg.hotwords)`；取消返回 `Ok(())`。
   - `Err(e)`: 若 `stt.is_fatal_error(&e)` 返回 `Err(e)`；否则 `emit Notice{level:"warn", message: format!("实时转写失败：{e}")}`、`emit LiveState listening`、drain `rx`、`seg.reset()`、`continue`。
   - `let text = normalize_transcript(&text)`; 空则同样重置并继续。
   - `emit LiveState { state: "transcript", detail: Some(text.clone()) }`。
   - `if is_stop_phrase(&text) { return Ok(()); }`
   - `if core.is_task_active() { core.stop_task(); tokio::time::sleep(80ms).await; }`
   - `let mut events = core.subscribe();`（在 submit 前）；`match core.submit_task(&text, "live") { Err(e) => { emit Notice error; emit LiveState listening; drain/reset; continue; } Ok(task) => ... }`
   - `emit LiveState { state: "thinking", detail: None }`；循环等待 `events.recv()`，同时 `tokio::select!` 监听 cancel、丢弃 `rx.recv()`、`tokio::time::sleep(50ms)` 轮询？直接用 `select! { _ = cancel.cancelled() => { core.stop_task(); return Ok(()); }, _ = rx.recv() => {}, ev = events.recv() => match ev ... }`。处理：`CoreEvent::Speak` 标记 `spoke = true`；`CoreEvent::ConfirmRequest { request } if request.task_id == task.id` 发 `LiveState { state: "tool", detail: Some("等待屏幕确认…".into()) }`；`CoreEvent::TaskFinished { task_id, summary, .. } if task_id == task.id` 若 `!spoke && !summary.trim().is_empty()` 且 TTS 未关闭（`core.config().tts.engine != TtsEngineKind::Off`）则取 `hooks.speak` 调用 `speak(summary)`；结束等待。
   - 若 TTS 未关闭：发 `LiveState { state: "speaking", detail: None }`；若 `hooks.is_speaking` 为 Some，每 100ms 轮询（select cancel，超时 180s），期间丢弃 `rx.recv()`；`is_speaking()` 变 false 退出。
   - `while rx.try_recv().is_ok() {}`；`seg.reset()`；发 `LiveState { state: "listening", detail: None }`；回到外层。

- [ ] **Step 4: 重写 `start_live` / `stop_live` / `finish_live`**

- `start_live`：若已运行返回错误；检查 `cfg.disclosure_accepted_at.is_none()` → 返回现有披露错误；`let stt = voice::build_stt(self, &cfg)?`（不再检查 Key/本机）；停止播报；`discard_talk()`；建 channel `(tx, rx)` 与 recorder slot（preflight 通过后再 `AudioInput::start`）；建 `LiveHandle { cancel, stop_audio }` 存入 `self.live`；`hooks.live_active = true`；发 `LiveState connecting`；spawn async：
  1. `spawn_blocking(stt.preflight)`，失败 `fail_live(&core, &e)`、`finish_live(&core)`、return；若 cancel 返回 `finish_live`。
  2. `AudioInput::start` 失败同样 `fail_live` + `finish_live`；成功存 slot。
  3. 发 `LiveState listening`；`match run_live_loop(core.clone(), stt, cfg.stt, cfg.live, rx, cancel.clone()).await { Ok(()) => {}, Err(e) => fail_live(&core, &e) }`；`finish_live(&core)`。
- `fail_live(core, msg)`：msg 非空时发 `LiveState error` + `Notice error "实时对话已结束：{msg}"`。
- `finish_live(core)`：清 `self.live`；`hooks.live_active=false`；发 `LiveState idle`；若 companion 是 Working/Thinking/Listening 且无活动任务则 Idle。
- `stop_live(&self)`：取出 handle 调 cancel 与 stop_audio；若 hooks.live_active 置 false 并发 idle；调用 `stop_speaking` hook；若 `is_task_active()` 调 `stop_task()`；清 `self.live`（幂等）。
- `is_live_active` 不变。

- [ ] **Step 5: 运行测试**

Run: `cargo test -p qingluo-core` 与 `cargo test --workspace`
Expected: PASS（旧 realtime 测试已随文件删除）。

---

### Task 5: 前端设置页、类型、Mock 与文案

**Files:**
- Modify: `src/types.ts`
- Modify: `src/mock.ts`
- Modify: `src/api.ts`
- Modify: `src/pages/settings/VoiceSection.tsx`
- Modify: `src/components/Rail.tsx`
- Modify: `src/pages/Onboarding.tsx`
- Modify: `src/pages/settings/AboutSection.tsx`
- Modify: `src/pages/Home.tsx`（如 Task 1 后仍有旧实时文案引用则清理）
- Test: `pnpm typecheck && pnpm build`

**Interfaces:**
- Produces: `SttConfig.engine: "apple" | "cloud"`；`TtsConfig.engine: "edge" | "mac" | "cloud" | "off"`，新增 `edgeVoice: string`、`macVoice: string`；`LiveConfig { silenceMs: number }`；`VoiceCatalog { edge: { id: string; label: string; note: string }[]; system: { id: string; name: string; lang: string }[] }`；`api.voiceCatalog()`。
- Consumes: Task 3 的 `voice_catalog` 命令；Task 2/3/4 配置字段。

- [ ] **Step 1: 更新类型与 API/Mock**

- `types.ts` 按 Interfaces 修改；`mock.ts` `defaultConfig()`：`stt.engine = "apple"`，`tts = { engine: "edge", enabled: true, provider: "siliconflow", baseUrl: "...", model: "FunAudioLLM/CosyVoice2-0.5B", keyAccount: "", voice: "FunAudioLLM/CosyVoice2-0.5B:alex", edgeVoice: "zh-CN-XiaoxiaoNeural", macVoice: "", speed: 1.0 }`，`live: { silenceMs: 800 }`。
- `mockInvoke` 增加 `voice_catalog` 返回内置示例（至少 2 个 edge 音色 + 2 个 system 音色）；`start_live` 删除 `engine !== "cloud"` 抛错，改为模拟 `connecting → listening → transcript → thinking → speaking → listening` 流程；`stop_live` 清定时器并 emit idle。
- `api.ts` 增加 `voiceCatalog: () => invoke<VoiceCatalog>("voice_catalog")`。

- [ ] **Step 2: 重做 `VoiceSection.tsx`**

- 移除 `SpeechModels` 组件、`speechModels`/`refresh`/`onEvent` 相关引用（后端命令保留）。
- ASR：`ToggleButtonGroup value={stt.engine}` 两项 `<ToggleButton value="apple">macOS 自带（Apple Speech）</ToggleButton>`、`<ToggleButton value="cloud">可配置 API</ToggleButton>`。
  - apple：`Alert severity="success"` 文案「使用 macOS 系统语音识别（SFSpeechRecognizer），无需 API Key；优先本机识别，首次使用会请求语音识别权限。音频与识别结果按系统能力可能由 Apple 处理。」
  - cloud：保留原 provider/baseUrl/model/key/Alert 内容与保存 Key 逻辑。
- TTS：`ToggleButtonGroup value={tts.engine}` 四项：edge「Edge-TTS（默认）」、mac「macOS 自带」、cloud「可配置 API」、off「关闭播报」；onChange 调 `setTts({ engine: v, enabled: v !== "off" })`。
  - edge：`TextField select` label「音色」value `tts.edgeVoice`，菜单来自 `catalog.edge`（`{v.label}（{v.id}）`）；若当前值不在列表中追加一个 `MenuItem`；helperText「免 API Key，需要联网；断网或服务失败时自动改用系统语音。」。
  - mac：若 `catalog.system.length > 0` 显示 `TextField select`「系统音色」，包含 `<MenuItem value="">自动（中文音色）</MenuItem>` 与 `{v.name}（{v.lang}）`；否则退回 TextField 手动输入；说明「macOS 使用系统自带的 say 命令；Windows 使用系统语音（SAPI）。完全离线。」。
  - cloud：保留原 baseUrl/model/key，音色字段绑定 `tts.voice`。
- 在组件挂载 `useEffect` 中 `api.voiceCatalog().then(setCatalog).catch(() => undefined)`。
- 保留语速 Slider、试听文本、试听按钮、试听结果 Alert、talking Alert。

- [ ] **Step 3: 文案更新**

- `Rail.tsx` tooltip：`liveActive ? "关闭实时对话" : "开启实时对话（使用当前语音识别与播报，无需百炼 Key）"`。
- `Onboarding.tsx`：第 133 行去掉「一个 Key …实时对话」，改为说明语音识别默认用 macOS 自带、播报默认 Edge-TTS；第 185 行实时模式披露改为「使用你当前选择的语音识别与播报服务；识别后的文字会交给你配置的规划模型。默认不依赖百炼实时服务。」。
- `AboutSection.tsx` 第 44 行去掉「一个 Key 打通语音识别、播报与实时对话」，改为「语音识别默认使用 macOS 自带，播报默认 Edge-TTS，也可配置自己的 API。」
- 全局 grep 确认没有残留「实时模式（需先配置百炼 Key）」或「开启本机语音识别时实时模式不可用」等旧提示。

- [ ] **Step 4: 验证**

Run: `pnpm typecheck && pnpm build`
Expected: PASS。

---

### Task 6: 全量验证与文档同步

**Files:**
- Modify: `README.md`（功能表「语音输入 / 语音播报 / 实时模式」与使用说明）
- Modify: 本计划复选框（如执行者选择勾选）

- [ ] **Step 1: 更新 README 功能描述**

- 语音输入：默认 macOS 自带 Apple Speech Framework（SFSpeechRecognizer，无需 Key）；可切换 OpenAI 兼容 API。
- 语音播报：默认 Edge-TTS（内置中文音色可选）；macOS 自带系统语音；可配置 OpenAI 兼容 `/audio/speech`；可关闭。
- 实时模式：本地语音闭环（当前 ASR + 任务规划/执行 + TTS），不需要百炼 Key；说明每句独立、说话期间不采集。
- 删除「实时模式需要百炼 Key / 本机识别时禁用」的描述。

- [ ] **Step 2: 运行全量验证**

Run:
```bash
cargo test --workspace
pnpm typecheck
pnpm build
(cd src-tauri && cargo check)
bash scripts/smoke-cli.sh
```
Expected: 全部通过，无警告级编译错误；若 `cargo check` 需要 ObjC 编译，确认 `cc` 输出包含 `apple_speech.m`。

- [ ] **Step 3: 记录需要真机手工验证的项**

最终汇报中列出：(1) 长按语音按钮不位移；(2) 首次 Apple 语音授权与中文识别；(3) Edge-TTS 试听/断网回退/音色切换；(4) 实时对话无需 Key 多轮与停止词；(5) 旧配置升级后 TTS 音色不串用。
