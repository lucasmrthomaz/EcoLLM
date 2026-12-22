use crate::config::{load_config, resolve_data_dir, save_config, Profile};
use crate::metrics;
use crate::opencode::{self, DelegateOptions};
use serde_json::{json, Value};
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const GAUGE_HTML: &str = include_str!("../ui/dist/gauge.html");

static OC_STATS_CACHE: OnceLock<
    Mutex<Option<(Instant, opencode::OpenCodeTodayStats, Option<String>)>>,
> = OnceLock::new();

fn get_cached_opencode_stats(
    cfg: &crate::config::Config,
) -> (opencode::OpenCodeTodayStats, Option<String>) {
    let cache = OC_STATS_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some((at, stats, warn)) = guard.as_ref() {
            if at.elapsed() < Duration::from_secs(15) {
                return (stats.clone(), warn.clone());
            }
        }
    }
    let (fresh, warn) = crate::opencode::stats::fetch_today_stats_detailed(cfg);
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((Instant::now(), fresh.clone(), warn.clone()));
    }
    (fresh, warn)
}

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
                "tools": {},
                "resources": {}
            },
            "serverInfo": {
                "name": "ecollm-opencode",
                "version": env!("CARGO_PKG_VERSION")
            }
        })),
        "ping" => Ok(json!({})),
        "resources/list" => Ok(json!({
            "resources": [{
                "uri": "ui://ecollm/gauge.html",
                "name": "EcoLLM Gauge",
                "description": "Interactive Antigravity quota vs. token savings speedometer gauge",
                "mimeType": "text/html;profile=mcp-app",
                "_meta": { "ui": { "prefersBorder": false } }
            }]
        })),
        "resources/read" => {
            let uri = params.get("uri").and_then(|v| v.as_str()).unwrap_or("");
            if uri == "ui://ecollm/gauge.html" {
                Ok(json!({
                    "contents": [{
                        "uri": "ui://ecollm/gauge.html",
                        "mimeType": "text/html;profile=mcp-app",
                        "text": GAUGE_HTML,
                        "_meta": { "ui": { "prefersBorder": false } }
                    }]
                }))
            } else {
                Err((-32602, format!("Unknown resource URI: {uri}")))
            }
        }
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
                            "new_session": { "type": "boolean", "description": "Force a fresh OpenCode session (default: false)." },
                            "context": { "type": "string", "description": "Relevant decisions, state, or findings from Antigravity to pass to OpenCode." },
                            "constraints": { "type": "array", "items": { "type": "string" }, "description": "Hard constraints or invariants OpenCode must respect (persisted in workspace handoff ledger)." },
                            "expected_outputs": { "type": "array", "items": { "type": "string" }, "description": "Specific deliverables or verification checks expected back." }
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
                            "direct_edit_limit": { "type": "integer" },
                            "clear_handoff": { "type": "boolean" },
                            "inject_handoff_context": { "type": "boolean" }
                        }
                    }
                },
                {
                    "name": "ecollm_gauge",
                    "description": "Show the EcoLLM Quota Gauge (Antigravity quota vs. token savings speedometer). Returns a real-time snapshot.",
                    "inputSchema": { "type": "object", "properties": {} },
                    "_meta": { "ui": { "resourceUri": "ui://ecollm/gauge.html" } }
                },
                {
                    "name": "ecollm_gauge_data",
                    "description": "Data/control plane for the EcoLLM Gauge UI. Returns a fresh snapshot and optionally applies settings.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "set_profile": { "type": "string", "enum": ["balanced", "aggressive", "passthrough"] },
                            "set_opencode_enabled": { "type": "boolean" },
                            "set_daily_quota_tokens": { "type": "integer" },
                            "set_opencode_daily_quota_tokens": { "type": "integer" },
                            "set_agy_preset": { "type": "string", "enum": ["tokens", "free", "pro", "ultra"] },
                            "calibrate_agy_remaining_pct": { "type": "number" },
                            "calibrate_agy_resets_in": { "type": "string" },
                            "reset_cooldown": { "type": "boolean" },
                            "reset_windows": { "type": "boolean" }
                        }
                    },
                    "_meta": { "ui": { "visibility": ["app"] } }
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

pub(crate) fn format_gauge_summary(snapshot: &crate::metrics::GaugeSnapshot) -> String {
    let agy_part = if snapshot.daily_quota_tokens == 0 {
        format!(
            "Antigravity {} tok na janela (modo Tokens Reais)",
            snapshot.today_antigravity_used_tokens
        )
    } else {
        let cal = if snapshot.agy_quota_calibrated {
            "calibrada"
        } else {
            "estimada"
        };
        format!(
            "Antigravity {}/{} usados ({}% restante, {}, cota {})",
            snapshot.today_antigravity_used_tokens,
            snapshot.daily_quota_tokens,
            (snapshot.remaining_percent * 10.0).round() / 10.0,
            snapshot.zone,
            cal
        )
    };
    format!(
        "EcoLLM Gauge: {}; OpenCode {} tok ativos ({}% offload, {}). Economizado hoje {} (terminal {} + OpenCode {}); autonomia {:.2}x. Perfil: {}.",
        agy_part,
        snapshot.opencode_stats.total_active_tokens,
        (snapshot.opencode_offload_percent * 10.0).round() / 10.0,
        snapshot.opencode_zone,
        snapshot.today_saved_tokens,
        snapshot.today_terminal_saved_tokens,
        snapshot.today_opencode_saved_tokens,
        snapshot.autonomy_multiplier,
        snapshot.profile
    )
}

pub(crate) fn build_gauge_json() -> (Value, String) {
    let data_dir = resolve_data_dir();
    let cfg = load_config(&data_dir);
    build_gauge_json_with_config(&cfg)
}

fn build_gauge_json_with_config(cfg: &crate::config::Config) -> (Value, String) {
    let data_dir = resolve_data_dir();
    let entries = metrics::read_metrics(&data_dir);
    let summary = metrics::compute_stats(&entries, None);
    let oc = opencode::detect_opencode(cfg);
    let (installed, version) = match &oc {
        Some(det) => (true, det.version.clone()),
        None => (false, None),
    };
    let (oc_stats, oc_stats_warn) = if installed {
        get_cached_opencode_stats(cfg)
    } else {
        (opencode::OpenCodeTodayStats::default(), None)
    };
    let snapshot = metrics::build_gauge_snapshot_detailed(
        cfg,
        &summary,
        installed,
        version,
        &oc_stats,
        oc_stats_warn.as_deref(),
    );
    let concise = format_gauge_summary(&snapshot);
    let val = serde_json::to_value(&snapshot).unwrap_or_else(|_| json!({}));
    (val, concise)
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
            let mut val = serde_json::to_value(&status).unwrap_or_else(|_| json!({}));
            let work_dir = dir
                .map(Path::to_path_buf)
                .or_else(|| std::env::current_dir().ok());
            if let Some(work_dir) = work_dir {
                let data_dir = resolve_data_dir();
                let handoff = crate::handoff::load_handoff(&data_dir, &work_dir);
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("handoff_entries".to_string(), json!(handoff.entries.len()));
                    obj.insert(
                        "pinned_constraints".to_string(),
                        json!(handoff.pinned_constraints),
                    );
                }
            }
            let text = serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".to_string());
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
                context: args.get("context").and_then(|v| v.as_str()).map(|s| s.to_string()),
                constraints: args
                    .get("constraints")
                    .and_then(|v| v.as_array())
                    .map(|arr| arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                    .unwrap_or_default(),
                expected_outputs: args
                    .get("expected_outputs")
                    .and_then(|v| v.as_array())
                    .map(|arr| arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                    .unwrap_or_default(),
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
            if let Some(v) = args.get("inject_handoff_context").and_then(|v| v.as_bool()) {
                cfg.opencode.inject_handoff_context = v;
            }

            if let Err(e) = save_config(&data_dir, &cfg) {
                return Ok(json!({
                    "content": [{ "type": "text", "text": format!("Failed to save config: {e}") }],
                    "isError": true
                }));
            }

            let mut note = String::new();
            if args.get("clear_handoff").and_then(|v| v.as_bool()) == Some(true) {
                match std::env::current_dir() {
                    Ok(work_dir) => match crate::handoff::clear_handoff(&data_dir, &work_dir) {
                        Ok(removed) => {
                            note = format!(
                                "\nHandoff ledger: {}",
                                if removed { "cleared" } else { "already empty" }
                            )
                        }
                        Err(e) => note = format!("\nFailed to clear handoff ledger: {e}"),
                    },
                    Err(e) => {
                        note = format!("\nFailed to resolve workspace for handoff clear: {e}")
                    }
                }
            }

            let text = serde_json::to_string_pretty(&cfg.opencode).unwrap_or_else(|_| "{}".to_string());
            Ok(json!({
                "content": [{ "type": "text", "text": format!("Updated OpenCode config:\n{text}{note}") }]
            }))
        }
        "ecollm_gauge" => {
            let data_dir = resolve_data_dir();
            let cfg = load_config(&data_dir);
            let (snapshot, concise) = build_gauge_json_with_config(&cfg);
            Ok(json!({
                "content": [{ "type": "text", "text": concise }],
                "structuredContent": snapshot
            }))
        }
        "ecollm_gauge_data" => {
            let data_dir = resolve_data_dir();
            let mut cfg = load_config(&data_dir);
            let mut modified = false;

            if let Some(v) = args.get("set_profile").and_then(|v| v.as_str()) {
                let profile = match v {
                    "balanced" => Some(Profile::Balanced),
                    "aggressive" => Some(Profile::Aggressive),
                    "passthrough" => Some(Profile::Passthrough),
                    _ => None,
                };
                if let Some(p) = profile {
                    cfg.apply_profile(p);
                    modified = true;
                }
            }
            if let Some(v) = args.get("set_opencode_enabled").and_then(|v| v.as_bool()) {
                cfg.opencode.enabled = v;
                modified = true;
            }
            if let Some(v) = args.get("set_daily_quota_tokens").and_then(|v| v.as_u64()) {
                cfg.daily_quota_tokens = v as usize;
                cfg.agy_quota_calibrated = v > 0;
                modified = true;
            }
            if let Some(preset) = args.get("set_agy_preset").and_then(|v| v.as_str()) {
                if let Err(e) = metrics::apply_agy_preset(&mut cfg, preset) {
                    return Ok(json!({
                        "content": [{ "type": "text", "text": e }],
                        "isError": true
                    }));
                }
                modified = true;
            }
            let cal_rem = args
                .get("calibrate_agy_remaining_pct")
                .and_then(|v| v.as_f64());
            let cal_resets = args
                .get("calibrate_agy_resets_in")
                .and_then(|v| v.as_str());
            if cal_rem.is_some() || cal_resets.is_some() {
                if let Err(e) =
                    metrics::calibrate_agy_quota(&data_dir, &mut cfg, cal_rem, cal_resets)
                {
                    return Ok(json!({
                        "content": [{ "type": "text", "text": e }],
                        "isError": true
                    }));
                }
                modified = true;
            }
            if let Some(v) = args
                .get("set_opencode_daily_quota_tokens")
                .and_then(|v| v.as_u64())
            {
                cfg.opencode_daily_quota_tokens = v as usize;
                modified = true;
            }
            if let Some(v) = args
                .get("set_direct_edit_max_lines")
                .and_then(|v| v.as_u64())
            {
                cfg.opencode.direct_edit_max_lines = v as usize;
                modified = true;
            }
            if args
                .get("reset_cooldown")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                let _ = opencode::clear_cooldown(&data_dir);
            }
            if args
                .get("reset_windows")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                let _ = std::fs::remove_file(metrics::quota_windows_path(&data_dir));
            }

            if modified {
                if let Err(e) = save_config(&data_dir, &cfg) {
                    return Ok(json!({
                        "content": [{ "type": "text", "text": format!("Failed to save config: {e}") }],
                        "isError": true
                    }));
                }
            }

            let (snapshot, _concise) = build_gauge_json_with_config(&cfg);
            Ok(json!({
                "content": [{ "type": "text", "text": "ok" }],
                "structuredContent": snapshot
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
        assert!(init_resp["result"]["capabilities"]["tools"].is_object());
        assert!(init_resp["result"]["capabilities"]["resources"].is_object());

        let notif = handle_jsonrpc_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
        assert!(notif.is_none());

        let list_resp = handle_jsonrpc_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
            .expect("tools/list returns response");
        let tools = list_resp["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 5);

        let gauge = tools.iter().find(|t| t["name"] == "ecollm_gauge").expect("gauge tool");
        assert_eq!(gauge["_meta"]["ui"]["resourceUri"], "ui://ecollm/gauge.html");
        assert!(gauge["_meta"].get("com.google.antigravity/ui").is_none());

        let gauge_data = tools.iter().find(|t| t["name"] == "ecollm_gauge_data").expect("gauge data tool");
        assert_eq!(gauge_data["_meta"]["ui"]["visibility"][0], "app");

        let status_resp = handle_jsonrpc_line(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"opencode_status","arguments":{}}}"#,
        )
        .expect("tools/call returns response");
        assert!(status_resp["result"]["content"][0]["text"].is_string());
    }

    #[test]
    fn mcp_resources_and_gauge_calls() {
        let tmp = std::env::temp_dir().join(format!("ecollm_mcp_gauge_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::env::set_var("ECOLLM_DATA_DIR", &tmp);
        std::fs::write(
            tmp.join("config.json"),
            r#"{"daily_quota_tokens":123456,"opencode":{"enabled":false,"binary_path":"Z:/definitely/missing/opencode"}}"#,
        )
        .unwrap();

        let list = handle_jsonrpc_line(r#"{"jsonrpc":"2.0","id":10,"method":"resources/list","params":{}}"#)
            .expect("resources/list");
        let resources = list["result"]["resources"].as_array().unwrap();
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0]["uri"], "ui://ecollm/gauge.html");
        assert_eq!(resources[0]["mimeType"], "text/html;profile=mcp-app");

        let read = handle_jsonrpc_line(
            r#"{"jsonrpc":"2.0","id":11,"method":"resources/read","params":{"uri":"ui://ecollm/gauge.html"}}"#,
        )
        .expect("resources/read");
        let text = read["result"]["contents"][0]["text"].as_str().unwrap();
        assert!(text.contains("EcoLLM Quota Gauge"));
        assert!(text.contains("<html"));

        let bad = handle_jsonrpc_line(
            r#"{"jsonrpc":"2.0","id":12,"method":"resources/read","params":{"uri":"ui://nope"}}"#,
        )
        .expect("bad resource returns error response");
        assert_eq!(bad["error"]["code"], -32602);

        let gauge = handle_jsonrpc_line(
            r#"{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"ecollm_gauge","arguments":{}}}"#,
        )
        .expect("ecollm_gauge");
        let snap = &gauge["result"]["structuredContent"];
        assert_eq!(snap["daily_quota_tokens"], 123456);
        assert!(snap["zone"].as_str().is_some());
        assert!(gauge["result"]["content"][0]["text"].as_str().unwrap().contains("EcoLLM Gauge"));

        let upd = handle_jsonrpc_line(
            r#"{"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"ecollm_gauge_data","arguments":{"set_profile":"aggressive","set_opencode_enabled":true,"set_daily_quota_tokens":654321,"set_opencode_daily_quota_tokens":88888}}}"#,
        )
        .expect("ecollm_gauge_data");
        assert_eq!(upd["result"]["content"][0]["text"], "ok");
        let snap2 = &upd["result"]["structuredContent"];
        assert_eq!(snap2["daily_quota_tokens"], 654321);
        assert_eq!(snap2["opencode_daily_quota_tokens"], 88888);
        assert_eq!(snap2["profile"], "aggressive");
        assert_eq!(snap2["opencode_enabled"], true);

        // confirm persisted
        let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(tmp.join("config.json")).unwrap()).unwrap();
        assert_eq!(saved["daily_quota_tokens"], 654321);
        assert_eq!(saved["opencode_daily_quota_tokens"], 88888);
        assert_eq!(saved["profile"], "aggressive");
        assert_eq!(saved["opencode"]["enabled"], true);

        std::env::remove_var("ECOLLM_DATA_DIR");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
