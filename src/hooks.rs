use crate::config::{load_config, resolve_data_dir, Config, Profile};
use crate::metrics;
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreToolInput {
    #[serde(default)]
    conversation_id: String,
    tool_call: Option<ToolCall>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToolCall {
    #[serde(default)]
    name: String,
    #[serde(default)]
    args: Value,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PreToolOutput {
    pub(crate) decision: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) overwrite: Option<HashMap<String, String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreInvocationInput {
    #[serde(default)]
    invocation_num: usize,
    #[serde(default)]
    conversation_id: String,
    #[serde(default)]
    transcript_path: String,
    #[serde(default)]
    artifact_directory_path: String,
}

#[derive(Debug, Serialize, Deserialize, Default)]
struct ConvNoticeState {
    last_notified_saved_tokens: usize,
    warned_60: bool,
    warned_80: bool,
}

pub fn run_pre_tool() -> i32 {
    let mut stdin_buf = String::new();
    if io::stdin().read_to_string(&mut stdin_buf).is_err() {
        println!(r#"{{"decision":"allow"}}"#);
        return 0;
    }

    let data_dir = resolve_data_dir();
    let cfg = load_config(&data_dir);
    let exe_path = env::current_exe().unwrap_or_else(|_| PathBuf::from("ecollm"));

    let out = handle_pre_tool_payload(&stdin_buf, &cfg, &exe_path);
    match serde_json::to_string(&out) {
        Ok(json) => println!("{json}"),
        Err(_) => println!(r#"{{"decision":"allow"}}"#),
    }
    0
}

pub(crate) fn handle_pre_tool_payload(
    stdin_json: &str,
    cfg: &Config,
    exe_path: &Path,
) -> PreToolOutput {
    let allow_only = PreToolOutput {
        decision: "allow",
        overwrite: None,
    };

    if cfg.profile == Profile::Passthrough {
        return allow_only;
    }

    let Ok(input) = serde_json::from_str::<PreToolInput>(stdin_json) else {
        return allow_only;
    };
    let Some(tool_call) = input.tool_call else {
        return allow_only;
    };

    if tool_call.name != "run_command" {
        return allow_only;
    }

    if tool_call
        .args
        .get("IsDaemon")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return allow_only;
    }

    let Some(cmd_line) = tool_call.args.get("CommandLine").and_then(|v| v.as_str()) else {
        return allow_only;
    };

    if should_bypass_command(cmd_line, &cfg.bypass_commands) {
        return allow_only;
    }

    let wrapped = build_portable_wrapper_command(
        exe_path,
        cmd_line,
        if input.conversation_id.is_empty() {
            None
        } else {
            Some(input.conversation_id.as_str())
        },
    );

    let mut overwrite = HashMap::new();
    overwrite.insert("CommandLine".to_string(), wrapped);

    PreToolOutput {
        decision: "allow",
        overwrite: Some(overwrite),
    }
}

pub fn should_bypass_command(cmd: &str, user_bypass: &[String]) -> bool {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return true;
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("ecollm") {
        return true;
    }

    const INTERACTIVE_OR_CONTROL: &[&str] = &[
        "vim ",
        "nvim ",
        "nano ",
        "less ",
        "more ",
        "ssh ",
        "code ",
        "cd ",
        "set-location ",
        "push-location ",
        "pop-location",
        "mkdir ",
        "new-item ",
        "rm ",
        "remove-item ",
        "cls",
        "clear",
        "exit",
        "read-host",
    ];

    for prefix in INTERACTIVE_OR_CONTROL {
        if lower == prefix.trim() || lower.starts_with(prefix) {
            return true;
        }
    }

    for pat in user_bypass {
        let p = pat.trim().to_ascii_lowercase();
        if !p.is_empty() && lower.contains(&p) {
            return true;
        }
    }

    false
}

pub fn build_portable_wrapper_command(
    exe_path: &Path,
    original_cmd: &str,
    conversation_id: Option<&str>,
) -> String {
    let b64 = B64.encode(original_cmd.as_bytes());
    let conv_flag = match conversation_id {
        Some(id) if !id.is_empty() => format!(" --conversation-id {id}"),
        _ => String::new(),
    };

    #[cfg(windows)]
    {
        let exe_expr = if let Ok(user_profile) = env::var("USERPROFILE") {
            let up = PathBuf::from(&user_profile);
            if let Ok(rel) = exe_path.strip_prefix(&up) {
                let rel_str = rel.to_string_lossy().replace('/', "\\");
                format!("& (Join-Path $env:USERPROFILE '{rel_str}')")
            } else {
                format!("& '{}'", exe_path.to_string_lossy())
            }
        } else {
            format!("& '{}'", exe_path.to_string_lossy())
        };
        format!("{exe_expr} exec --shell pwsh --b64 {b64}{conv_flag}")
    }

    #[cfg(not(windows))]
    {
        let exe_expr = if let Ok(home) = env::var("HOME") {
            let hp = PathBuf::from(&home);
            if let Ok(rel) = exe_path.strip_prefix(&hp) {
                format!("\"$HOME/{}\"", rel.to_string_lossy())
            } else {
                format!("\"{}\"", exe_path.to_string_lossy())
            }
        } else {
            format!("\"{}\"", exe_path.to_string_lossy())
        };
        format!("{exe_expr} exec --shell sh --b64 {b64}{conv_flag}")
    }
}

pub fn run_pre_invocation() -> i32 {
    let mut stdin_buf = String::new();
    if io::stdin().read_to_string(&mut stdin_buf).is_err() {
        println!("{{}}");
        return 0;
    }

    let data_dir = resolve_data_dir();
    let cfg = load_config(&data_dir);
    let out = handle_pre_invocation_payload(&stdin_buf, &data_dir, &cfg);
    println!("{out}");
    0
}

pub(crate) fn handle_pre_invocation_payload(
    stdin_json: &str,
    data_dir: &Path,
    cfg: &Config,
) -> String {
    let Ok(input) = serde_json::from_str::<PreInvocationInput>(stdin_json) else {
        return "{}".to_string();
    };

    // Fast path: only evaluate once per turn at invocationNum == 0
    if input.invocation_num != 0 {
        return "{}".to_string();
    }

    let entries = metrics::read_metrics(data_dir);
    let conv_filter = if input.conversation_id.is_empty() {
        None
    } else {
        Some(input.conversation_id.as_str())
    };
    let stats = metrics::compute_stats(&entries, conv_filter);

    // Estimate transcript context size from file size (~4 bytes/token)
    let context_tokens = if !input.transcript_path.is_empty() {
        fs::metadata(&input.transcript_path)
            .map(|m| (m.len() / 4) as usize)
            .unwrap_or(0)
    } else {
        0
    };

    let budget = cfg.context_budget_tokens.max(1);
    let ctx_pct = (context_tokens as f64 / budget as f64) * 100.0;

    // Load/update debounce state
    let state_path = if !input.artifact_directory_path.is_empty() {
        PathBuf::from(&input.artifact_directory_path)
            .join("scratch")
            .join(".ecollm_state.json")
    } else {
        data_dir.join(".ecollm_state.json")
    };

    let mut all_states: HashMap<String, ConvNoticeState> = fs::read_to_string(&state_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    let conv_key = if input.conversation_id.is_empty() {
        "default".to_string()
    } else {
        input.conversation_id.clone()
    };
    let mut state = all_states.remove(&conv_key).unwrap_or_default();

    let mut user_md: Option<String> = None;
    let mut model_msg = String::new();

    if ctx_pct >= 80.0 && !state.warned_80 {
        state.warned_80 = true;
        state.warned_60 = true;
        user_md = Some(format!(
            "EcoLLM: context at ~{:.0}% (~{}k/{}k tok). Run `/compact` to free context.",
            ctx_pct,
            context_tokens / 1000,
            budget / 1000
        ));
        model_msg = "Context >80% budget: keep tool reads targeted and responses concise.".to_string();
    } else if ctx_pct >= 60.0 && !state.warned_60 {
        state.warned_60 = true;
        user_md = Some(format!(
            "EcoLLM: context at ~{:.0}% (~{}k/{}k tok). Consider `/compact` soon.",
            ctx_pct,
            context_tokens / 1000,
            budget / 1000
        ));
    } else if stats.total_saved_tokens.saturating_sub(state.last_notified_saved_tokens)
        >= cfg.savings_notice_step_tokens
    {
        state.last_notified_saved_tokens = stats.total_saved_tokens;
        user_md = Some(format!(
            "EcoLLM: saved ~{:.1}k tokens this session ({:.0}% avg) · context ~{}k/{}k",
            stats.total_saved_tokens as f64 / 1000.0,
            stats.saved_percent,
            context_tokens / 1000,
            budget / 1000
        ));
    }

    let Some(md) = user_md else {
        return "{}".to_string();
    };

    all_states.insert(conv_key, state);
    if let Some(parent) = state_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(serialized) = serde_json::to_string_pretty(&all_states) {
        let _ = fs::write(&state_path, serialized);
    }

    let result = serde_json::json!({
        "injectSteps": [
            {
                "systemMessage": {
                    "systemMessage": model_msg,
                    "metadata": {
                        "user_markdown": md
                    }
                }
            }
        ],
        "terminationBehavior": ""
    });

    result.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pre_tool_rewrites_run_command_and_skips_bypass() {
        let cfg = Config::default();
        let exe = Path::new("ecollm");

        let payload = r#"{
            "conversationId": "c-123",
            "toolCall": {
                "id": "t1",
                "name": "run_command",
                "args": { "CommandLine": "cargo test" }
            }
        }"#;
        let out = handle_pre_tool_payload(payload, &cfg, exe);
        assert_eq!(out.decision, "allow");
        let cmd = out.overwrite.unwrap().get("CommandLine").unwrap().clone();
        assert!(cmd.contains("exec --shell"));
        assert!(cmd.contains("--conversation-id c-123"));

        let daemon_payload = r#"{
            "toolCall": {
                "name": "run_command",
                "args": { "CommandLine": "npm run dev", "IsDaemon": true }
            }
        }"#;
        let out_daemon = handle_pre_tool_payload(daemon_payload, &cfg, exe);
        assert!(out_daemon.overwrite.is_none());

        let non_cmd_payload = r#"{
            "toolCall": {
                "name": "read_file",
                "args": { "Path": "foo.rs" }
            }
        }"#;
        let out_non = handle_pre_tool_payload(non_cmd_payload, &cfg, exe);
        assert!(out_non.overwrite.is_none());
    }

    #[test]
    fn pre_invocation_skips_nonzero_invocation_num() {
        let tmp = env::temp_dir().join(format!("ecollm_hook_test_{}", std::process::id()));
        let cfg = Config::default();
        let payload = r#"{"invocationNum": 2, "conversationId": "c1"}"#;
        assert_eq!(handle_pre_invocation_payload(payload, &tmp, &cfg), "{}");
    }
}
