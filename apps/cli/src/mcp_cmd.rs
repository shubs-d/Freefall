//! `freefall mcp`: Model Context Protocol (MCP) JSON-RPC 2.0 server over stdio (Phase 4).
//!
//! Lets external coding or research agents invoke Freefall desktop tasks, Guide mode,
//! per-app notes, and readiness diagnostics — every call passing through the exact same
//! `PolicyEngine`, `ActuationGate`, and hash-chained `AuditWriter`.

use crate::ProviderArg;
use crate::doctor::collect_report;
use crate::run::{self, BackendArg, RunArgs};
use freefall_core::{AppNotesStore, AppPaths};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    #[serde(default)]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Debug, Serialize)]
struct JsonRpcResponse {
    jsonrpc: &'static str,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<Value>,
}

pub async fn exec() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let stdin = io::stdin();
    let mut reader = io::BufReader::new(stdin.lock());
    let mut line = String::new();

    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(resp_json) = handle_mcp_line(trimmed).await {
            let mut out = io::stdout().lock();
            writeln!(out, "{resp_json}")?;
            out.flush()?;
        }
    }
    Ok(())
}

/// Handle a single JSON-RPC 2.0 request line, returning `Some(serialized_response)` for
/// requests with an `id`, or `None` for notifications.
pub async fn handle_mcp_line(raw: &str) -> Option<String> {
    let req: JsonRpcRequest = match serde_json::from_str(raw) {
        Ok(r) => r,
        Err(e) => {
            let err_resp = JsonRpcResponse {
                jsonrpc: "2.0",
                id: Value::Null,
                result: None,
                error: Some(json!({"code": -32700, "message": format!("parse error: {e}")})),
            };
            return serde_json::to_string(&err_resp).ok();
        }
    };

    // Notifications (no `id`) produce no JSON-RPC response.
    let id = req.id?;

    let resp = match req.method.as_str() {
        "initialize" => JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: Some(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {
                    "tools": {}
                },
                "serverInfo": {
                    "name": "freefall",
                    "version": env!("CARGO_PKG_VERSION")
                }
            })),
            error: None,
        },
        "ping" => JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: Some(json!({})),
            error: None,
        },
        "tools/list" => JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: Some(json!({
                "tools": mcp_tool_definitions()
            })),
            error: None,
        },
        "tools/call" => {
            let res = dispatch_tool_call(&req.params).await;
            JsonRpcResponse {
                jsonrpc: "2.0",
                id,
                result: Some(res),
                error: None,
            }
        }
        other => JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(json!({
                "code": -32601,
                "message": format!("method not found: {other}")
            })),
        },
    };

    serde_json::to_string(&resp).ok()
}

fn mcp_tool_definitions() -> Value {
    json!([
        {
            "name": "freefall_run_task",
            "description": "Execute a desktop computer-use task under Freefall's PolicyEngine, ActuationGate, and SHA-256 audit log.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "prompt": { "type": "string" },
                    "provider": { "type": "string", "enum": ["gemini", "groq", "openai_compat", "anthropic", "fake"] },
                    "dry_run": { "type": "boolean" },
                    "max_steps": { "type": "integer" }
                },
                "required": ["prompt"]
            }
        },
        {
            "name": "freefall_guide_task",
            "description": "Draw desktop overlay annotations (arrows, boxes, callouts) and explain steps without clicking or typing.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "prompt": { "type": "string" },
                    "provider": { "type": "string", "enum": ["gemini", "groq", "openai_compat", "anthropic", "fake"] }
                },
                "required": ["prompt"]
            }
        },
        {
            "name": "freefall_doctor",
            "description": "Inspect Freefall platform readiness (display server, keychain, audio/Whisper, OCR, local model servers).",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        },
        {
            "name": "freefall_notes",
            "description": "Read or update per-app Markdown notes (`list`, `get`, or `append`).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["list", "get", "append"] },
                    "app": { "type": "string" },
                    "note": { "type": "string" }
                },
                "required": ["action"]
            }
        }
    ])
}

fn parse_prov(s: Option<&str>) -> ProviderArg {
    match s.unwrap_or("gemini") {
        "groq" => ProviderArg::Groq,
        "openai_compat" => ProviderArg::OpenaiCompat,
        "anthropic" => ProviderArg::Anthropic,
        "fake" => ProviderArg::Fake,
        _ => ProviderArg::Gemini,
    }
}

async fn dispatch_tool_call(params: &Value) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    match name {
        "freefall_doctor" => match collect_report().await {
            Ok(rep) => json!({
                "content": [{
                    "type": "text",
                    "text": serde_json::to_string_pretty(&rep).unwrap_or_default()
                }],
                "isError": false
            }),
            Err(e) => tool_err(&e.to_string()),
        },
        "freefall_notes" => {
            let Ok(paths) = AppPaths::detect() else {
                return tool_err("failed to detect AppPaths");
            };
            let store = AppNotesStore::new(paths.notes_dir());
            let action = args.get("action").and_then(Value::as_str).unwrap_or("list");
            match action {
                "list" => match store.list() {
                    Ok(list) => {
                        let apps: Vec<String> = list.into_iter().map(|e| e.app).collect();
                        tool_ok(&serde_json::to_string(&apps).unwrap_or_default())
                    }
                    Err(e) => tool_err(&e.to_string()),
                },
                "get" => {
                    let app = args.get("app").and_then(Value::as_str).unwrap_or("");
                    match store.load(app) {
                        Ok(Some(md)) => tool_ok(&md),
                        Ok(None) => tool_ok(""),
                        Err(e) => tool_err(&e.to_string()),
                    }
                }
                "append" => {
                    let app = args.get("app").and_then(Value::as_str).unwrap_or("");
                    let note = args.get("note").and_then(Value::as_str).unwrap_or("");
                    match store.append_bullet(app, note) {
                        Ok(p) => tool_ok(&format!("saved {}", p.display())),
                        Err(e) => tool_err(&e.to_string()),
                    }
                }
                other => tool_err(&format!("unknown notes action '{other}'")),
            }
        }
        "freefall_run_task" | "freefall_guide_task" => {
            let Some(prompt) = args.get("prompt").and_then(Value::as_str) else {
                return tool_err("missing required argument 'prompt'");
            };
            let prov = parse_prov(args.get("provider").and_then(Value::as_str));
            let guide = name == "freefall_guide_task";
            let dry_run = args
                .get("dry_run")
                .and_then(Value::as_bool)
                .unwrap_or(matches!(prov, ProviderArg::Fake));
            let max_steps = args
                .get("max_steps")
                .and_then(Value::as_u64)
                .unwrap_or(12)
                .clamp(1, 40) as u32;

            if prompt.trim_start().starts_with("/workflow") {
                return tool_err("Workflows require a direct user command");
            }
            let res = run::exec(RunArgs {
                prompt: prompt.to_owned(),
                provider: Some(prov),
                model: None,
                fallback_provider: None,
                fallback_model: None,
                base_url: None,
                api_key_account: None,
                backend: BackendArg::Auto,
                display: None,
                dry_run,
                guide,
                sandbox_xvfb: false,
                tts: false,
                max_steps,
                preset: None,
                auto_approve_sensitive: false,
                fixture: None,
                audit_dir: None,
                external_bus: None,
                external_gate: None,
                out_timings: None,
            })
            .await;

            match res {
                Ok(()) => tool_ok("Freefall session completed and audit chain verified."),
                Err(e) => tool_err(&e.to_string()),
            }
        }
        other => tool_err(&format!("unknown MCP tool '{other}'")),
    }
}

fn tool_ok(text: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": false
    })
}

fn tool_err(text: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mcp_initialize_list_and_call_roundtrip() {
        let init = handle_mcp_line(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#)
            .await
            .expect("init response");
        let v: Value = serde_json::from_str(&init).expect("json");
        assert_eq!(v["result"]["serverInfo"]["name"], "freefall");

        // Notification without `id` returns None
        assert!(
            handle_mcp_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
                .await
                .is_none()
        );

        let list = handle_mcp_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
            .await
            .expect("tools/list");
        let lv: Value = serde_json::from_str(&list).expect("json");
        assert_eq!(lv["result"]["tools"].as_array().expect("arr").len(), 4);

        let doc = handle_mcp_line(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"freefall_doctor","arguments":{}}}"#,
        )
        .await
        .expect("doctor call");
        let dv: Value = serde_json::from_str(&doc).expect("json");
        assert_eq!(dv["result"]["isError"], false);
    }
}
