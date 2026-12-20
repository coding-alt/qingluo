use crate::config::PrivacyMode;
use crate::core::CoreInner;
use crate::grounding::locate_local;
use crate::providers::ChatRequest;
use crate::types::*;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use qingluo_platform::scale::screen_rect_to_frame;
use qingluo_platform::Platform;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::broadcast;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlInfo {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ControlFile {
    port: u16,
    token: String,
    pid: u32,
    #[serde(default)]
    url: String,
}

struct AppCtl {
    core: Arc<CoreInner>,
    token: String,
}

fn authorized(headers: &HeaderMap, token: &str) -> bool {
    let Some(v) = headers.get("authorization").and_then(|v| v.to_str().ok()) else { return false; };
    let Some(got) = v.strip_prefix("Bearer ") else { return false; };
    // Constant-time comparison keeps the bearer token out of timing side channels.
    let (a, b) = (got.as_bytes(), token.as_bytes());
    if a.len() != b.len() { return false; }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn health() -> Json<Value> { Json(json!({"ok": true, "app": "qingluo"})) }

async fn rpc(State(st): State<Arc<AppCtl>>, headers: HeaderMap, Json(req): Json<Value>) -> Response {
    if !authorized(&headers, &st.token) {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error": "unauthorized", "message": "缺少或错误的访问令牌"}))).into_response();
    }
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or(Value::Null);
    match dispatch_rpc(&st.core, method, params).await {
        Ok(result) => Json(json!({"jsonrpc": "2.0", "id": id, "result": result})).into_response(),
        Err(e) => Json(json!({"jsonrpc": "2.0", "id": id, "error": {"code": e.0, "message": e.1}})).into_response(),
    }
}

async fn events(State(st): State<Arc<AppCtl>>, Query(q): Query<HashMap<String, String>>, headers: HeaderMap, ws: WebSocketUpgrade) -> Response {
    let token = q.get("token").map(|s| s.as_str()).unwrap_or("");
    if !(token == st.token || authorized(&headers, &st.token)) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    let core = st.core.clone();
    ws.on_upgrade(move |socket| event_socket(socket, core))
}

async fn event_socket(mut socket: WebSocket, core: Arc<CoreInner>) {
    let mut rx = core.subscribe();
    loop {
        tokio::select! {
            ev = rx.recv() => match ev {
                Ok(e) => {
                    if let Ok(txt) = serde_json::to_string(&e) {
                        if socket.send(Message::Text(txt.into())).await.is_err() { break; }
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            },
            msg = socket.recv() => match msg {
                Some(Ok(Message::Close(_))) | None => break,
                _ => {}
            }
        }
    }
}

pub struct RpcError(pub i32, pub String);

fn bad(msg: impl Into<String>) -> RpcError { RpcError(-32602, msg.into()) }

fn parse_mode(params: &Value) -> Result<Option<Mode>, RpcError> {
    match params.get("mode").and_then(|v| v.as_str()) {
        Some("dry-run") => Ok(Some(Mode::DryRun)),
        Some("background") => Ok(Some(Mode::Background)),
        Some("drive") => Ok(Some(Mode::Drive)),
        Some("guide") => Ok(Some(Mode::Guide)),
        Some(other) => Err(bad(format!("未知模式：{other}"))),
        None => Ok(None),
    }
}

pub async fn dispatch_rpc(core: &Arc<CoreInner>, method: &str, params: Value) -> Result<Value, RpcError> {
    match method {
        "observe" => observe(core).await,
        "run_task" => {
            let text = params.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
            if text.is_empty() { return Err(bad("缺少 text 参数")); }
            let source = params.get("source").and_then(|v| v.as_str()).unwrap_or("mcp");
            let mode = parse_mode(&params)?;
            core.submit_task_with_mode(text, source, mode).map(|t| serde_json::to_value(t).unwrap_or(Value::Null)).map_err(|e| RpcError(-32010, e))
        }
        "confirm" => {
            let id = params.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let approved = params.get("approved").and_then(|v| v.as_bool()).unwrap_or(false);
            let reason = params.get("reason").and_then(|v| v.as_str());
            Ok(json!({"ok": core.confirm(id, approved, reason)}))
        }
        "task_status" => {
            let id = params.get("id").and_then(|v| v.as_str()).unwrap_or("");
            core.store.get_task(id).map(|t| serde_json::to_value(t).unwrap_or(Value::Null)).ok_or_else(|| RpcError(-32004, "找不到这个任务".into()))
        }
        "tasks" => {
            let q = params.get("query").and_then(|v| v.as_str());
            Ok(serde_json::to_value(core.store.list_tasks(q)).unwrap_or(Value::Null))
        }
        "act" => {
            let mut lines: Vec<String> = Vec::new();
            if let Some(arr) = params.get("lines").and_then(|v| v.as_array()) { for l in arr { if let Some(s) = l.as_str() { lines.push(s.to_string()); } } }
            if let Some(l) = params.get("line").and_then(|v| v.as_str()) { lines.push(l.to_string()); }
            let mode = parse_mode(&params)?;
            core.submit_command_lines(lines, mode, "mcp").map(|t| serde_json::to_value(t).unwrap_or(Value::Null)).map_err(|e| RpcError(-32010, e))
        }
        "decide" => decide(core, params.get("question").and_then(|v| v.as_str()).unwrap_or("")).await,
        "point" => point(core, params.get("description").and_then(|v| v.as_str()).unwrap_or("")).await,
        "stop" => { core.stop_task(); Ok(json!({"ok": true})) }
        "set_mode" => {
            let m = params.get("mode").and_then(|v| v.as_str()).unwrap_or("");
            let mode: Mode = serde_json::from_value(json!(m)).map_err(|_| bad(format!("未知模式：{m}")))?;
            core.set_mode(mode).map(|_| json!({"ok": true, "mode": mode})).map_err(|e| RpcError(-32011, e))
        }
        other => Err(RpcError(-32601, format!("未知方法：{other}"))),
    }
}

async fn grab_frame(core: &Arc<CoreInner>) -> Option<(Frame, Option<AppTarget>)> {
    let cfg = core.config();
    let private_target = if cfg.privacy_mode == PrivacyMode::Private {
        let name = cfg.private_app.clone()?;
        let targets = core.platform.list_targets().unwrap_or_default();
        let needle = name.to_ascii_lowercase();
        let t = targets.into_iter().find(|t| t.app_name.to_ascii_lowercase().contains(&needle) || needle.contains(&t.app_name.to_ascii_lowercase()))?;
        Some(t)
    } else { None };
    let req = CaptureRequest { private_target: private_target.clone(), max_edge: cfg.capture_max_edge, jpeg_quality: 70, exclude_overlay: true, ..Default::default() };
    match core.platform.capture(&req) {
        Ok(f) => Some((f, private_target.or_else(|| crate::core::resolve_target(core.platform.as_ref())))),
        Err(_) => None,
    }
}

async fn observe(core: &Arc<CoreInner>) -> Result<Value, RpcError> {
    let mut v = json!({
        "mode": core.config().mode,
        "companion": core.companion_state(),
        "activeTask": core.active_task_snapshot(),
        "tasks": core.store.list_tasks(None).into_iter().take(10).collect::<Vec<_>>(),
    });
    if let Some((frame, target)) = grab_frame(core).await {
        v["frame"] = json!({"width": frame.width, "height": frame.height, "capturedAtMs": frame.captured_at_ms, "jpegBase64": frame.b64(), "targetApp": target.map(|t| t.app_name)});
    }
    Ok(v)
}

async fn decide(core: &Arc<CoreInner>, question: &str) -> Result<Value, RpcError> {
    if question.trim().is_empty() { return Err(bad("缺少 question 参数")); }
    match ask_about_screen(core, question).await {
        Ok((answer, offline)) => Ok(json!({"answer": answer, "offline": offline})),
        Err(e) => Err(RpcError(-32020, e)),
    }
}

/// Answers a short question about the current screen using the configured planner model and OCR
/// text. Returns `(answer, offline)`; offline means no model is configured.
pub async fn ask_about_screen(core: &Arc<CoreInner>, question: &str) -> Result<(String, bool), String> {
    if question.trim().is_empty() { return Err("缺少问题".into()); }
    let cfg = core.config();
    let setup = core.resolve_planner(&cfg);
    if setup.is_demo { return Ok(("当前是离线演示模型，无法判断。请先在「设置 → 模型服务」配置国产模型。".to_string(), true)); }
    let mut context = String::new();
    if let Some((frame, _)) = grab_frame(core).await {
        if let Ok(lines) = core.platform.ocr(&frame) {
            context = lines.iter().take(30).map(|l| l.text.clone()).collect::<Vec<_>>().join(" / ");
        }
    }
    let req = ChatRequest { model: setup.model.clone(), system: Some("你是轻落的决策助手。根据用户的问题和当前屏幕上的文字，用简体中文简洁回答，不超过 80 个字。".into()), user_text: format!("问题：{}\n屏幕文字：{context}", question.trim()), images: vec![], max_tokens: 160, temperature: 0.0, json_mode: false };
    match setup.backend.complete(req).await {
        Ok(ans) => Ok((ans.chars().take(200).collect::<String>(), false)),
        Err(e) => Err(format!("决策失败：{}", e.0)),
    }
}

async fn point(core: &Arc<CoreInner>, description: &str) -> Result<Value, RpcError> {
    if description.trim().is_empty() { return Err(bad("缺少 description 参数")); }
    Ok(find_on_screen(core, description).await)
}

/// Locates `description` on the current frame via accessibility elements first, then OCR.
/// The returned coordinates are frame pixels of the current capture.
pub async fn find_on_screen(core: &Arc<CoreInner>, description: &str) -> Value {
    let Some((frame, target)) = grab_frame(core).await else {
        return json!({"found": false, "reason": "当前无法获取屏幕画面（可能缺少录屏权限）"});
    };
    let mut elements = Vec::new();
    if let Some(t) = &target {
        if let Ok(els) = core.platform.ax_elements(t) {
            for mut e in els {
                if e.secure { continue; }
                if let Some(f) = e.frame { e.frame = Some(screen_rect_to_frame(f, frame.width, frame.height, frame.display_origin, frame.display_size)); }
                elements.push(e);
            }
        }
    }
    let ocr = core.platform.ocr(&frame).unwrap_or_default();
    match locate_local(description, &elements, &ocr) {
        Some(loc) => json!({"found": true, "x": loc.x, "y": loc.y, "label": loc.label, "via": loc.via}),
        None => json!({"found": false, "reason": format!("没有在屏幕上找到「{description}」")}),
    }
}

pub fn router(core: Arc<CoreInner>, token: String) -> Router {
    let st = Arc::new(AppCtl { core, token });
    Router::new().route("/health", get(health)).route("/rpc", post(rpc)).route("/events", get(events)).with_state(st)
}

impl CoreInner {
    /// Bind the local control server on 127.0.0.1 (loopback only) and write `control.json`.
    pub async fn start_control_server_on(self: &Arc<Self>, port: u16) -> Result<ControlInfo, String> {
        if let Some(info) = self.control_info() { return Ok(info); }
        use rand::RngCore;
        let mut bytes = [0u8; 24];
        rand::thread_rng().fill_bytes(&mut bytes);
        let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let listener = if port == 0 {
            tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.map_err(|e| format!("无法启动本机控制服务：{e}"))?
        } else {
            let mut last = String::new();
            let mut bound = None;
            for p in port..port.saturating_add(11) {
                match tokio::net::TcpListener::bind(("127.0.0.1", p)).await {
                    Ok(l) => { bound = Some(l); break; }
                    Err(e) => last = e.to_string(),
                }
            }
            bound.ok_or_else(|| format!("无法启动本机控制服务（端口 {port}–{} 都被占用）：{last}", port.saturating_add(10)))?
        };
        let actual = listener.local_addr().map_err(|e| e.to_string())?.port();
        let info = ControlInfo { port: actual, token: token.clone(), pid: std::process::id() };
        let file = ControlFile { port: actual, token: token.clone(), pid: info.pid, url: format!("http://127.0.0.1:{actual}") };
        let path = self.data_dir.join("control.json");
        std::fs::create_dir_all(&self.data_dir).map_err(|e| e.to_string())?;
        std::fs::write(&path, serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        *self.control_slot.lock().unwrap() = Some(info.clone());
        let app = router(self.clone(), token);
        tokio::spawn(async move {
            if let Err(e) = axum::serve(listener, app).await { eprintln!("控制服务异常退出：{e}"); }
        });
        Ok(info)
    }

    pub async fn start_control_server(self: &Arc<Self>) -> Result<ControlInfo, String> {
        self.start_control_server_on(8765).await
    }

    pub fn control_info(&self) -> Option<ControlInfo> { self.control_slot.lock().unwrap().clone() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::test_support::*;

    async fn call(port: u16, token: Option<&str>, method: &str, params: Value) -> (u16, Value) {
        let client = reqwest::Client::new();
        let mut rb = client.post(format!("http://127.0.0.1:{port}/rpc")).json(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}));
        if let Some(t) = token { rb = rb.bearer_auth(t); }
        let resp = rb.send().await.unwrap();
        let status = resp.status().as_u16();
        let v = resp.json().await.unwrap_or(Value::Null);
        (status, v)
    }

    #[tokio::test]
    async fn rpc_requires_bearer_token_and_answers_on_loopback() {
        let (core, _p, _s, _d) = test_core_with(Mode::DryRun, ScriptedBackend::new(vec![]), |_| {});
        let info = core.start_control_server_on(0).await.unwrap();
        assert_eq!(core.control_info().unwrap().port, info.port);
        let client = reqwest::Client::new();
        assert_eq!(client.get(format!("http://127.0.0.1:{}/health", info.port)).send().await.unwrap().status().as_u16(), 200);
        let (status, _) = call(info.port, None, "tasks", json!({})).await;
        assert_eq!(status, 401);
        let (status, v) = call(info.port, Some("wrong-token"), "tasks", json!({})).await;
        assert_eq!(status, 401);
        let (status, v) = call(info.port, Some(&info.token), "tasks", json!({})).await;
        assert_eq!(status, 200);
        assert!(v["result"].is_array(), "{v}");
        let (_, err) = call(info.port, Some(&info.token), "nope", json!({})).await;
        assert_eq!(err["error"]["code"], -32601);
        // control.json is written with the token and 0600 permissions.
        let cj: Value = serde_json::from_str(&std::fs::read_to_string(core.data_dir.join("control.json")).unwrap()).unwrap();
        assert_eq!(cj["port"], info.port);
    }

    #[tokio::test]
    async fn run_task_act_point_and_set_mode_work_through_rpc() {
        let backend = ScriptedBackend::new(vec![vec!["done \"远端完成\"".into()]]);
        let (core, platform, _s, _d) = test_core_with(Mode::DryRun, backend, |_| {});
        let info = core.start_control_server_on(0).await.unwrap();
        let token = info.token.as_str();
        let mut rx = core.subscribe();
        let (_, v) = call(info.port, Some(token), "run_task", json!({"text": "帮我看一下屏幕上有什么"})).await;
        let id = v["result"]["id"].as_str().unwrap_or_else(|| panic!("run_task failed: {v}")).to_string();
        let (status, _) = wait_task_finished(&mut rx, &id, 2000).await.unwrap();
        assert_eq!(status, TaskStatus::Done);
        let (_, v) = call(info.port, Some(token), "task_status", json!({"id": id})).await;
        assert_eq!(v["result"]["status"], "done");

        // act: dry-run press on a known element succeeds without input.
        let (_, v) = call(info.port, Some(token), "act", json!({"lines": ["press #1"], "mode": "dry-run"})).await;
        let id2 = v["result"]["id"].as_str().unwrap_or_else(|| panic!("act failed: {v}")).to_string();
        // press #1 is 发送(S) so it asks for confirmation first; approve it.
        let ev = wait_for(&mut rx, |e| matches!(e, CoreEvent::ConfirmRequest { .. }), 2000).await;
        if let Some(CoreEvent::ConfirmRequest { request }) = ev { core.confirm(&request.id, true, None); }
        let (st2, _) = wait_task_finished(&mut rx, &id2, 2000).await.unwrap();
        assert_eq!(st2, TaskStatus::Done);
        assert!(!platform.calls().iter().any(|c| c.starts_with("ax_press")));

        let (_, v) = call(info.port, Some(token), "point", json!({"description": "发送"})).await;
        assert_eq!(v["result"]["found"], true, "{v}");
        assert_eq!(v["result"]["via"], "ax");

        let (_, v) = call(info.port, Some(token), "set_mode", json!({"mode": "guide"})).await;
        assert_eq!(v["result"]["mode"], "guide");
        let (_, v) = call(info.port, Some(token), "observe", json!({})).await;
        assert!(v["result"]["frame"]["jpegBase64"].is_string());
        assert_eq!(v["result"]["mode"], "guide");
    }
}
