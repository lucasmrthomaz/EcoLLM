use crate::config::{load_config, resolve_data_dir, save_config};
use crate::opencode::{self, DelegateOptions};
use serde_json::{json, Value};
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;

pub fn run_mcp_server() -> i32 {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = io::BufWriter::new(stdout.lock());

    let mut line = String::new();
    loop {
        line.clear();
        let Ok(n) = reader.read_line(&mut line) else {
            break;
        };
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if let Some(resp) = handle_jsonrpc_line(trimmed) {
            if let Ok(serialized) = serde_json::to_string(&resp) {
                if writeln!(writer, "{serialized}").is_err() || writer.flush().is_err() {
                    break;
                }
            }
        }
    }
    0
}

pub(crate) fn handle_jsonrpc_line(line: &str) -> Option<Value> {
    let req: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": format!("Parse error: {e}") }
            }));
        }
    };

    let id = req.get("id").cloned();
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    // Notifications (no id) do not receive a JSON-RPC response
    let req_id = id?;

    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {
                "tools": {}
            },
            "serverInfo": {
                "name": "ecollm-opencode",
                "version": env!("CARGO_PKG_VERSION")
            }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({
            "tools": [
                {
                    "name": "opencode_status",
                    "description": "Check whether OpenCode is installed locally, whether its localhost HTTP server is reachable, and view the active overlay configuration.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "dir": { "type": "string", "description": "Optional workspace directory to check saved OpenCode session ID." }
                        }
                    }
                },
                {
                    "name": "opencode_run",
                    "description": "Delegate a coding, exploration, refactoring, test, or debugging task to the local OpenCode agent (using v2 background service or --server, with v1 fallback) and return a compact summary + changed files.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "task": { "type": "string", "description": "Clear instruction for OpenCode to execute." },
                            "dir": { "type": "string", "description": "Target workspace directory (defaults to current working directory)." },
                            "complexity": { "type": "string", "enum": ["fast", "default", "deep"], "description": "Optional complexity tier to route to model_fast / model / model_deep." },
                            "model": { "type": "string", "description": "Optional explicit provider/model#variant override." },
                            "worktree": { "type": "string", "description": "Optional git worktree name (or 'auto') for isolated execution (OpenCode v2+)." },
                            "archived": { "type": "boolean", "description": "Create/run session as archived (defaults to config archived=true)." },
                            "fork": { "type": "boolean", "description": "Fork the session before continuing." },
                            "files": { "type": "array", "items": { "type": "string" }, "description": "Optional file paths to attach (-f) to the prompt." },
                            "session_id": { "type": "string", "description": "Optional explicit OpenCode session ID to continue." },
                            "continue_session": { "type": "boolean", "description": "Continue the last OpenCode session for this workspace (default: true)." },
                            "new_session": { "type": "boolean", "description": "Force a fresh OpenCode session (default: false)." }
                        },
                        "required": ["task"]
                    }
                },
                {
                    "name": "opencode_configure",
                    "description": "Enable/disable the OpenCode overlay or update its models (default/fast/deep), server URL, binary path, archived default, or auto-approve setting.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "enabled": { "type": "boolean" },
                            "model": { "type": "string" },
                            "model_fast": { "type": "string" },
                            "model_deep": { "type": "string" },
                            "server_url": { "type": "string" },
                            "binary_path": { "type": "string" },
                            "auto_approve": { "type": "boolean" },
                            "continue_session": { "type": "boolean" },
                            "archived": { "type": "boolean" },
                            "enforce_delegation": { "type": "boolean" },
                            "direct_edit_limit": { "type": "integer" }
                        }
                    }
                }
            ]
        })),
        "tools/call" => handle_tool_call(&params),
        _ => Err((-32601, format!("Method not found: {method}"))),
    };

    Some(match result {
        Ok(res) => json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": res
        }),
        Err((code, msg)) => json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "error": { "code": code, "message": msg }
        }),
    })
}

fn handle_tool_call(params: &Value) -> Result<Value, (i32, String)> {
    let name = params
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or((-32602, "Missing tool name".to_string()))?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    match name {
        "opencode_status" => {
            let dir = args.get("dir").and_then(|v| v.as_str()).map(Path::new);
            let status = opencode::get_status(dir);
            let text = serde_json::to_string_pretty(&status).unwrap_or_else(|_| "{}".to_string());
            Ok(json!({
                "content": [{ "type": "text", "text": text }]
            }))
        }
        "opencode_run" => {
            let task = args
                .get("task")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .ok_or((-32602, "Missing required argument: task".to_string()))?;

            let files = args
                .get("files")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();

            let opts = DelegateOptions {
                task,
                dir: args.get("dir").and_then(|v| v.as_str()).map(|s| s.to_string()),
                model: args.get("model").and_then(|v| v.as_str()).map(|s| s.to_string()),
                complexity: args.get("complexity").and_then(|v| v.as_str()).map(|s| s.to_string()),
                session_id: args.get("session_id").and_then(|v| v.as_str()).map(|s| s.to_string()),
                continue_session: args.get("continue_session").and_then(|v| v.as_bool()),
                new_session: args.get("new_session").and_then(|v| v.as_bool()).unwrap_or(false),
                worktree: args.get("worktree").and_then(|v| v.as_str()).map(|s| s.to_string()),
                archived: args.get("archived").and_then(|v| v.as_bool()),
                fork: args.get("fork").and_then(|v| v.as_bool()).unwrap_or(false),
                files,
            };

            match opencode::delegate_task(&opts) {
                Ok(res) => {
                    let report = opencode::format_delegate_report(&res);
                    Ok(json!({
                        "content": [{ "type": "text", "text": report }],
                        "isError": !res.ok
                    }))
                }
                Err(err_msg) => Ok(json!({
                    "content": [{ "type": "text", "text": err_msg }],
                    "isError": true
                })),
            }
        }
        "opencode_configure" => {
            let data_dir = resolve_data_dir();
            let mut cfg = load_config(&data_dir);
            if let Some(v) = args.get("enabled").and_then(|v| v.as_bool()) {
                cfg.opencode.enabled = v;
            }
            if let Some(v) = args.get("model").and_then(|v| v.as_str()) {
                cfg.opencode.model = if v.trim().is_empty() { None } else { Some(v.trim().to_string()) };
            }
            if let Some(v) = args.get("model_fast").and_then(|v| v.as_str()) {
                cfg.opencode.model_fast = if v.trim().is_empty() { None } else { Some(v.trim().to_string()) };
            }
            if let Some(v) = args.get("model_deep").and_then(|v| v.as_str()) {
                cfg.opencode.model_deep = if v.trim().is_empty() { None } else { Some(v.trim().to_string()) };
            }
            if let Some(v) = args.get("server_url").and_then(|v| v.as_str()) {
                cfg.opencode.server_url = if v.trim().is_empty() { None } else { Some(v.trim().to_string()) };
            }
            if let Some(v) = args.get("binary_path").and_then(|v| v.as_str()) {
                cfg.opencode.binary_path = if v.trim().is_empty() { None } else { Some(v.trim().to_string()) };
            }
            if let Some(v) = args.get("auto_approve").and_then(|v| v.as_bool()) {
                cfg.opencode.auto_approve = v;
            }
            if let Some(v) = args.get("continue_session").and_then(|v| v.as_bool()) {
                cfg.opencode.continue_session = v;
            }
            if let Some(v) = args.get("archived").and_then(|v| v.as_bool()) {
                cfg.opencode.archived = v;
            }
            if let Some(v) = args.get("enforce_delegation").and_then(|v| v.as_bool()) {
                cfg.opencode.enforce_delegation = v;
            }
            if let Some(v) = args.get("direct_edit_limit").and_then(|v| v.as_u64()) {
                cfg.opencode.direct_edit_limit = v as usize;
            }

            if let Err(e) = save_config(&data_dir, &cfg) {
                return Ok(json!({
                    "content": [{ "type": "text", "text": format!("Failed to save config: {e}") }],
                    "isError": true
                }));
            }

            let text = serde_json::to_string_pretty(&cfg.opencode).unwrap_or_else(|_| "{}".to_string());
            Ok(json!({
                "content": [{ "type": "text", "text": format!("Updated OpenCode config:\n{text}") }]
            }))
        }
        _ => Err((-32602, format!("Unknown tool: {name}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_initialize_and_tools_list() {
        let init_resp = handle_jsonrpc_line(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#)
            .expect("initialize returns response");
        assert_eq!(init_resp["result"]["serverInfo"]["name"], "ecollm-opencode");

        let notif = handle_jsonrpc_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
        assert!(notif.is_none());

        let list_resp = handle_jsonrpc_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
            .expect("tools/list returns response");
        let tools = list_resp["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 3);

        let status_resp = handle_jsonrpc_line(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"opencode_status","arguments":{}}}"#,
        )
        .expect("tools/call returns response");
        assert!(status_resp["result"]["content"][0]["text"].is_string());
    }
}
