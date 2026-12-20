//! MCP (Model Context Protocol) server: newline-delimited JSON-RPC over stdio, or HTTP POST
//! (`/mcp`) with a bearer token. Exposes the same nine tools as the local control service.

use crate::control::dispatch_rpc;
use crate::core::CoreInner;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::sync::Arc;

pub const PROTOCOL_VERSION: &str = "2025-03-26";
pub const TOOL_NAMES: &[&str] = &["observe", "run_task", "task_status", "tasks", "act", "decide", "point", "stop", "set_mode"];

fn obj(props: Value, required: &[&str]) -> Value {
    let mut schema = json!({"type": "object", "properties": props});
    if !required.is_empty() { schema["required"] = json!(required); }
    schema
}

pub fn tool_list() -> Vec<Value> {
    vec![
        json!({"name": "observe", "description": "查看轻落当前状态：模式、正在执行的任务、最近任务列表，以及当前屏幕截图（base64 JPEG）。只读，不操作电脑。", "inputSchema": obj(json!({}), &[])}),
        json!({"name": "run_task", "description": "让轻落用规划模型完成一个中文自然语言任务（看屏幕、逐步点击输入）。涉及发送/删除/支付/凭据的操作会先请用户在屏幕上确认。任务异步执行，可用 task_status 查询进度。", "inputSchema": obj(json!({"text": {"type": "string", "description": "完整的中文任务描述"}, "source": {"type": "string", "description": "调用来源标识，默认 mcp"}}), &["text"])}),
        json!({"name": "task_status", "description": "查询某个任务的详细状态和步骤记录。", "inputSchema": obj(json!({"id": {"type": "string", "description": "任务 ID"}}), &["id"])}),
        json!({"name": "tasks", "description": "列出历史任务，可按关键词搜索。", "inputSchema": obj(json!({"query": {"type": "string", "description": "可选搜索词"}}), &[])}),
        json!({"name": "act", "description": "直接执行一条或多条轻落操作命令（如 press #1、click 100 200、type \"你好\"、scroll down 500），走与桌面端相同的安全闸门和当前模式。", "inputSchema": obj(json!({"lines": {"type": "array", "items": {"type": "string"}, "description": "按顺序执行的命令"}, "line": {"type": "string", "description": "单条命令（与 lines 二选一）"}, "mode": {"type": "string", "enum": ["dry-run", "background", "drive", "guide"], "description": "可选：覆盖本次执行的模式"}}), &[])}),
        json!({"name": "decide", "description": "根据当前屏幕文字回答一个简短问题（使用已配置的决策/规划模型）。", "inputSchema": obj(json!({"question": {"type": "string", "description": "要判断的问题"}}), &["question"])}),
        json!({"name": "point", "description": "在当前屏幕上查找文字或控件的位置，优先用界面元素树，其次用 OCR。返回坐标与匹配文字。", "inputSchema": obj(json!({"description": {"type": "string", "description": "要查找的文字或控件名称"}}), &["description"])}),
        json!({"name": "stop", "description": "立即停止当前任务、播报与屏幕标记。", "inputSchema": obj(json!({}), &[])}),
        json!({"name": "set_mode", "description": "切换运行模式：dry-run 预演（不操作）、background 后台、drive 接管、guide 教学。有任务执行中时不能切换。", "inputSchema": obj(json!({"mode": {"type": "string", "enum": ["dry-run", "background", "drive", "guide"]}}), &["mode"])}),
    ]
}

fn map_tool(name: &str, args: &Value) -> Option<(&'static str, Value)> {
    let a = if args.is_object() { args.clone() } else { json!({}) };
    Some(match name {
        "observe" => ("observe", json!({})),
        "run_task" => ("run_task", a),
        "task_status" => ("task_status", a),
        "tasks" => ("tasks", a),
        "act" => ("act", a),
        "decide" => ("decide", a),
        "point" => ("point", a),
        "stop" => ("stop", json!({})),
        "set_mode" => ("set_mode", a),
        _ => return None,
    })
}

/// Handles one JSON-RPC message. Returns None for notifications (no `id`).
pub async fn handle_request(core: &Arc<CoreInner>, req: &Value) -> Option<Value> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let Some(id) = id else { return None; };
    let params = req.get("params").cloned().unwrap_or(Value::Null);
    let result: Result<Value, (i32, String)> = match method {
        "initialize" => {
            let requested = params.get("protocolVersion").and_then(|v| v.as_str()).unwrap_or(PROTOCOL_VERSION);
            let version = if requested == "2024-11-05" { requested } else { PROTOCOL_VERSION };
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "qingluo", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "轻落（Qingluo）桌面操作助手。中文任务用 run_task；需要精确定位时用 point；执行底层命令用 act；操作会遵循轻落设置的运行模式与安全确认。"
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_list() })),
        "tools/call" => {
            let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match map_tool(name, &args) {
                None => Err((-32602, format!("未知工具：{name}"))),
                Some((method, mapped)) => match dispatch_rpc(core, method, mapped).await {
                    Ok(v) => {
                        let text = serde_json::to_string_pretty(&v).unwrap_or_else(|_| "null".into());
                        Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": false }))
                    }
                    Err(e) => Ok(json!({ "content": [{ "type": "text", "text": format!("错误：{}", e.1) }], "isError": true })),
                },
            }
        }
        other => Err((-32601, format!("未知方法：{other}"))),
    };
    Some(match result {
        Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
        Err((code, message)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }),
    })
}

/// Serves newline-delimited JSON-RPC on stdin/stdout until EOF.
pub async fn serve_stdio(core: Arc<CoreInner>) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let stdin = tokio::io::stdin();
    let mut lines = BufReader::new(stdin).lines();
    let mut stdout = tokio::io::stdout();
    while let Ok(Some(line)) = lines.next_line().await {
        let line = line.trim();
        if line.is_empty() { continue; }
        let resp = match serde_json::from_str::<Value>(line) {
            Ok(req) => match handle_request(&core, &req).await {
                Some(r) => r,
                None => continue,
            },
            Err(e) => json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": format!("JSON 解析失败：{e}") } }),
        };
        if let Ok(mut s) = serde_json::to_string(&resp) {
            s.push('\n');
            if stdout.write_all(s.as_bytes()).await.is_err() { break; }
            if stdout.flush().await.is_err() { break; }
        }
    }
}

struct HttpCtl {
    core: Arc<CoreInner>,
    token: String,
}

fn bearer_ok(headers: &HeaderMap, token: &str) -> bool {
    let Some(v) = headers.get("authorization").and_then(|v| v.to_str().ok()) else { return false; };
    let Some(got) = v.strip_prefix("Bearer ") else { return false; };
    let (a, b) = (got.as_bytes(), token.as_bytes());
    if a.len() != b.len() { return false; }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn mcp_post(State(st): State<Arc<HttpCtl>>, headers: HeaderMap, Json(req): Json<Value>) -> Response {
    if !bearer_ok(&headers, &st.token) {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error": "unauthorized", "message": "缺少或错误的访问令牌"}))).into_response();
    }
    match handle_request(&st.core, &req).await {
        Some(r) => Json(r).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

async fn health() -> Json<Value> { Json(json!({"ok": true, "server": "qingluo-mcp"})) }

pub fn http_router(core: Arc<CoreInner>, token: String) -> Router {
    Router::new().route("/health", get(health)).route("/mcp", post(mcp_post)).with_state(Arc::new(HttpCtl { core, token }))
}

pub async fn serve_http(core: Arc<CoreInner>, port: u16, token: String) -> Result<(), String> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.map_err(|e| format!("无法监听端口 {port}：{e}"))?;
    axum::serve(listener, http_router(core, token)).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::test_support::*;
    use crate::types::Mode;

    #[tokio::test]
    async fn initialize_list_and_call_tools() {
        let core = test_core_with(Mode::DryRun, ScriptedBackend::new(vec![vec!["done \"好了\"".into()]]), |_| {}).0;
        let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"t","version":"1"}}});
        let r = handle_request(&core, &init).await.unwrap();
        assert_eq!(r["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert_eq!(r["result"]["serverInfo"]["name"], "qingluo");
        assert!(r["result"]["capabilities"]["tools"].is_object());
        // notifications get no response
        assert!(handle_request(&core, &json!({"jsonrpc":"2.0","method":"notifications/initialized"})).await.is_none());

        let list = handle_request(&core, &json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).await.unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 9);
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, TOOL_NAMES);
        for t in tools {
            assert_eq!(t["inputSchema"]["type"], "object");
            assert!(t["description"].as_str().unwrap().chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)), "descriptions should be Chinese");
        }

        // Call tasks (empty list) and point.
        let r = handle_request(&core, &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"tasks","arguments":{}}})).await.unwrap();
        assert_eq!(r["result"]["isError"], false);
        let text = r["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.starts_with('['), "{text}");
        let r = handle_request(&core, &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"point","arguments":{"description":"发送"}}})).await.unwrap();
        let text = r["result"]["content"][0]["text"].as_str().unwrap();
        let v: Value = serde_json::from_str(text).unwrap();
        assert_eq!(v["found"], true, "{text}");

        // run_task actually starts a task.
        let r = handle_request(&core, &json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"run_task","arguments":{"text":"随便做点什么"}}})).await.unwrap();
        assert_eq!(r["result"]["isError"], false, "{r}");
        let v: Value = serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert!(v["id"].as_str().unwrap().starts_with("t-"));
        // act with missing args is reported as a tool error, not a protocol error.
        let r = handle_request(&core, &json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"act","arguments":{}}})).await.unwrap();
        assert_eq!(r["result"]["isError"], true);
        // unknown tool -> JSON-RPC error
        let r = handle_request(&core, &json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"nope","arguments":{}}})).await.unwrap();
        assert_eq!(r["error"]["code"], -32602);
        // set_mode works through MCP once the task above has finished.
        for _ in 0..50 { if !core.is_task_active() { break; } tokio::time::sleep(std::time::Duration::from_millis(20)).await; }
        let r = handle_request(&core, &json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"set_mode","arguments":{"mode":"guide"}}})).await.unwrap();
        assert_eq!(r["result"]["isError"], false, "{r}");
        assert_eq!(core.config().mode, Mode::Guide);
    }

    #[tokio::test]
    async fn http_endpoint_requires_bearer_and_answers() {
        let core = test_core_with(Mode::DryRun, ScriptedBackend::new(vec![]), |_| {}).0;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = http_router(core.clone(), "mcp-secret-token".into());
        tokio::spawn(async move { let _ = axum::serve(listener, app).await; });
        let client = reqwest::Client::new();
        let body = json!({"jsonrpc":"2.0","id":1,"method":"tools/list"});
        let resp = client.post(format!("http://127.0.0.1:{port}/mcp")).json(&body).send().await.unwrap();
        assert_eq!(resp.status().as_u16(), 401);
        let resp = client.post(format!("http://127.0.0.1:{port}/mcp")).bearer_auth("wrong").json(&body).send().await.unwrap();
        assert_eq!(resp.status().as_u16(), 401);
        let resp = client.post(format!("http://127.0.0.1:{port}/mcp")).bearer_auth("mcp-secret-token").json(&body).send().await.unwrap();
        assert_eq!(resp.status().as_u16(), 200);
        let v: Value = resp.json().await.unwrap();
        assert_eq!(v["result"]["tools"].as_array().unwrap().len(), 9);
        // Notification -> 202 with no body.
        let note = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        let resp = client.post(format!("http://127.0.0.1:{port}/mcp")).bearer_auth("mcp-secret-token").json(&note).send().await.unwrap();
        assert_eq!(resp.status().as_u16(), 202);
    }

    #[tokio::test]
    async fn stdio_serves_newline_delimited_json() {
        // Drive handle_request the way serve_stdio does to verify response shapes for the handshake sequence.
        let core = test_core_with(Mode::DryRun, ScriptedBackend::new(vec![]), |_| {}).0;
        let lines = [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"observe","arguments":{}}}"#,
        ];
        let mut out = Vec::new();
        for (i, l) in lines.iter().enumerate() {
            let req: Value = serde_json::from_str(l).unwrap();
            if let Some(r) = handle_request(&core, &req).await { out.push(r); }
            let _ = i;
        }
        assert_eq!(out.len(), 3);
        assert_eq!(out[0]["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(out[2]["result"]["content"][0]["type"], "text");
        let obs: Value = serde_json::from_str(out[2]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(obs["mode"], "dry-run");
    }
}
