use crate::config::{load_config, resolve_data_dir, Config, Profile};
use crate::metrics;
use crate::opencode;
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
    #[serde(default)]
    artifact_directory_path: String,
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
    pub(crate) reason: Option<String>,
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
#[serde(default)]
struct ConvNoticeState {
    last_notified_saved_tokens: usize,
    warned_60: bool,
    warned_80: bool,
    opencode_announced: bool,
    was_in_cooldown: bool,
    last_notified_opencode_runs: usize,
    turn_direct_edits: usize,
}

fn resolve_state_path(artifact_directory_path: &str, data_dir: &Path) -> PathBuf {
    if !artifact_directory_path.is_empty() {
        PathBuf::from(artifact_directory_path)
            .join("scratch")
            .join(".ecollm_state.json")
    } else {
        data_dir.join(".ecollm_state.json")
    }
}

fn load_all_states(state_path: &Path) -> HashMap<String, ConvNoticeState> {
    fs::read_to_string(state_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_all_states(state_path: &Path, all_states: &HashMap<String, ConvNoticeState>) {
    if let Some(parent) = state_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(serialized) = serde_json::to_string_pretty(all_states) {
        let _ = fs::write(state_path, serialized);
    }
}

fn is_exempt_edit_path(path_str: &str) -> bool {
    let norm = path_str.replace('\\', "/").to_ascii_lowercase();
    norm.contains("/.gemini/antigravity/brain/")
        || norm.contains("/.gemini/config/")
        || norm.ends_with("/.gemini/config")
}

pub(crate) fn estimate_direct_edit_lines(tool_name: &str, args: &Value) -> Option<usize> {
    if tool_name == "write_file" {
        return args
            .get("Content")
            .and_then(|v| v.as_str())
            .map(|s| s.lines().count().max(1));
    }
    if tool_name == "edit_file" {
        if let Some(edits) = args.get("Edits").and_then(|v| v.as_array()) {
            let mut total = 0usize;
            for item in edits {
                let t = item
                    .get("Target")
                    .and_then(|v| v.as_str())
                    .map(|s| s.lines().count())
                    .unwrap_or(0);
                let r = item
                    .get("Replacement")
                    .and_then(|v| v.as_str())
                    .map(|s| s.lines().count())
                    .unwrap_or(0);
                total += t.max(r).max(1);
            }
            return Some(total);
        }
        let target_lines = args
            .get("Target")
            .and_then(|v| v.as_str())
            .map(|s| s.lines().count());
        let repl_lines = args
            .get("Replacement")
            .and_then(|v| v.as_str())
            .map(|s| s.lines().count());
        if target_lines.is_some() || repl_lines.is_some() {
            return Some(target_lines.unwrap_or(0).max(repl_lines.unwrap_or(0)).max(1));
        }
    }
    None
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

    let out = handle_pre_tool_payload(&stdin_buf, &cfg, &exe_path, &data_dir);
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
    data_dir: &Path,
) -> PreToolOutput {
    let allow_only = PreToolOutput {
        decision: "allow",
        reason: None,
        overwrite: None,
    };

    let Ok(input) = serde_json::from_str::<PreToolInput>(stdin_json) else {
        return allow_only;
    };
    let Some(tool_call) = input.tool_call else {
        return allow_only;
    };

    // Passthrough profile disables both terminal compression and forced OpenCode delegation.
    if cfg.profile == Profile::Passthrough {
        return allow_only;
    }

    if tool_call.name == "write_file" || tool_call.name == "edit_file" {
        if cfg.opencode.enabled
            && cfg.opencode.enforce_delegation
            && opencode::has_opencode_binary(cfg)
        {
            // Auto-fallback when OpenCode is in active 429/quota cooldown
            if opencode::quota_guard::active_cooldown(data_dir).is_some() {
                return allow_only;
            }
            let target_path = tool_call
                .args
                .get("Path")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if !is_exempt_edit_path(target_path) {
                // Aggressive profile enforces strict delegation (0 trivial lines allowed).
                let effective_max_lines = if cfg.profile == Profile::Aggressive {
                    0
                } else {
                    cfg.opencode.direct_edit_max_lines
                };
                if effective_max_lines > 0 {
                    if let Some(lines) =
                        estimate_direct_edit_lines(&tool_call.name, &tool_call.args)
                    {
                        if lines <= effective_max_lines {
                            return allow_only;
                        }
                    }
                }
                let state_path = resolve_state_path(&input.artifact_directory_path, data_dir);
                let mut all_states = load_all_states(&state_path);
                let conv_key = if input.conversation_id.is_empty() {
                    "default".to_string()
                } else {
                    input.conversation_id.clone()
                };
                let mut state = all_states.remove(&conv_key).unwrap_or_default();
                state.turn_direct_edits += 1;
                let count = state.turn_direct_edits;
                all_states.insert(conv_key, state);
                save_all_states(&state_path, &all_states);

                let effective_edit_limit = if cfg.profile == Profile::Aggressive {
                    0
                } else {
                    cfg.opencode.direct_edit_limit
                };
                if count > effective_edit_limit {
                    return PreToolOutput {
                        decision: "deny",
                        reason: Some(format!(
                            "EcoLLM OpenCode Overlay (profile={}): direct edit limit ({}/turn, max_lines={}) reached. Delegate edits via call_mcp_tool(ServerName='ecollm_ecollm-opencode', ToolName='opencode_run') to save Antigravity tokens (or switch to 'ecollm mode passthrough' / 'ecollm opencode off').",
                            cfg.profile, effective_edit_limit, effective_max_lines
                        )),
                        overwrite: None,
                    };
                }
            }
        }
        return allow_only;
    }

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
        reason: None,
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
    let opencode_runs = entries
        .iter()
        .filter(|e| e.category == "opencode")
        .count();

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

    // Quota fuel indicator (local estimate, 0 model tokens)
    let daily_quota = cfg.daily_quota_tokens.max(1);
    let used_tokens = stats
        .today_compressed_tokens
        .max(metrics::scan_antigravity_transcripts_today().1);
    let used_pct = (used_tokens as f64 / daily_quota as f64) * 100.0;
    let remaining_pct = (100.0 - used_pct).max(0.0);
    let fuel_emoji = if remaining_pct > 45.0 {
        "🟢"
    } else if remaining_pct >= 20.0 {
        "🟡"
    } else {
        "🔴"
    };
    let fuel_msg = format!(
        "EcoLLM Quota {} {:.0}% restante (~{}k/{}k usados hoje)",
        fuel_emoji,
        remaining_pct,
        used_tokens / 1000,
        daily_quota / 1000
    );

    let state_path = resolve_state_path(&input.artifact_directory_path, data_dir);
    let mut all_states = load_all_states(&state_path);

    let conv_key = if input.conversation_id.is_empty() {
        "default".to_string()
    } else {
        input.conversation_id.clone()
    };
    let mut state = all_states.remove(&conv_key).unwrap_or_default();

    // Reset per-turn direct edit counter at the start of every turn
    let had_edits = state.turn_direct_edits > 0;
    state.turn_direct_edits = 0;

    let mut user_parts: Vec<String> = Vec::new();
    let mut model_msgs: Vec<String> = Vec::new();
    user_parts.push(fuel_msg);

    if cfg.profile != Profile::Passthrough && cfg.opencode.enabled && opencode::has_opencode_binary(cfg) {
        if let Some((_cd, rem_secs)) = opencode::quota_guard::active_cooldown(data_dir) {
            state.was_in_cooldown = true;
            let rem_label = metrics::format_duration_hm(rem_secs);
            user_parts.push(format!(
                "EcoLLM OpenCode: cooldown 429 ({rem_label} restante) · fallback direto Antigravity ativo"
            ));
            model_msgs.push(format!(
                "OpenCode is in quota cooldown ({rem_label} remaining): Antigravity direct edits are automatically permitted until cooldown expires."
            ));
        } else if !state.opencode_announced || state.was_in_cooldown {
            let recovered = state.was_in_cooldown;
            state.opencode_announced = true;
            state.was_in_cooldown = false;
            let prefix = if recovered {
                "OpenCode cooldown expired — OpenCode-First is ACTIVE again"
            } else {
                "OpenCode-First is ACTIVE"
            };
            user_parts.push(format!(
                "EcoLLM OpenCode Overlay: ON (profile={}) · delegating execution to OpenCode",
                cfg.profile
            ));
            model_msgs.push(format!(
                "{prefix} (profile={}): always use call_mcp_tool(ServerName='ecollm_ecollm-opencode', ToolName='opencode_run') primarily for exploration, implementation, edits, refactoring, tests, and debugging until OpenCode's tokens/quota are exhausted.",
                cfg.profile
            ));
        } else if opencode_runs > state.last_notified_opencode_runs {
            state.last_notified_opencode_runs = opencode_runs;
            let oc_saved = stats
                .by_category
                .get("opencode")
                .map(|c| c.saved_tokens)
                .unwrap_or(0);
            user_parts.push(format!(
                "EcoLLM OpenCode: {opencode_runs} task(s) delegated · ~{oc_saved} tokens saved"
            ));
        }
    }

    if ctx_pct >= 80.0 && !state.warned_80 {
        state.warned_80 = true;
        state.warned_60 = true;
        user_parts.push(format!(
            "EcoLLM: context at ~{:.0}% (~{}k/{}k tok). Run `/compact` to free context.",
            ctx_pct,
            context_tokens / 1000,
            budget / 1000
        ));
        model_msgs.push(
            "Context >80% budget: keep tool reads targeted and responses concise.".to_string(),
        );
    } else if ctx_pct >= 60.0 && !state.warned_60 {
        state.warned_60 = true;
        user_parts.push(format!(
            "EcoLLM: context at ~{:.0}% (~{}k/{}k tok). Consider `/compact` soon.",
            ctx_pct,
            context_tokens / 1000,
            budget / 1000
        ));
    } else if stats
        .total_saved_tokens
        .saturating_sub(state.last_notified_saved_tokens)
        >= cfg.savings_notice_step_tokens
    {
        state.last_notified_saved_tokens = stats.total_saved_tokens;
        user_parts.push(format!(
            "EcoLLM: saved ~{:.1}k tokens this session ({:.0}% avg) · context ~{}k/{}k",
            stats.total_saved_tokens as f64 / 1000.0,
            stats.saved_percent,
            context_tokens / 1000,
            budget / 1000
        ));
    }

    if user_parts.is_empty() && model_msgs.is_empty() {
        if had_edits {
            all_states.insert(conv_key, state);
            save_all_states(&state_path, &all_states);
        }
        return "{}".to_string();
    }

    all_states.insert(conv_key, state);
    save_all_states(&state_path, &all_states);

    let md = user_parts.join(" | ");
    let model_msg = model_msgs.join(" ");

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
        let tmp = env::temp_dir().join(format!("ecollm_hook_pt_{}", std::process::id()));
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
        let out = handle_pre_tool_payload(payload, &cfg, exe, &tmp);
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
        let out_daemon = handle_pre_tool_payload(daemon_payload, &cfg, exe, &tmp);
        assert!(out_daemon.overwrite.is_none());

        let non_cmd_payload = r#"{
            "toolCall": {
                "name": "read_file",
                "args": { "Path": "foo.rs" }
            }
        }"#;
        let out_non = handle_pre_tool_payload(non_cmd_payload, &cfg, exe, &tmp);
        assert!(out_non.overwrite.is_none());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn pre_tool_denies_third_direct_edit_when_opencode_enforced() {
        let tmp = env::temp_dir().join(format!("ecollm_hook_guard_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let fake_bin = tmp.join("fake_opencode.exe");
        fs::create_dir_all(&tmp).unwrap();
        fs::write(&fake_bin, "").unwrap();

        let mut cfg = Config::default();
        cfg.opencode.enabled = true;
        cfg.opencode.enforce_delegation = true;
        cfg.opencode.direct_edit_limit = 2;
        cfg.opencode.binary_path = Some(fake_bin.to_string_lossy().to_string());

        let edit_payload = r#"{
            "conversationId": "c-guard",
            "toolCall": {
                "name": "edit_file",
                "args": { "Path": "d:/Projetos/EcoLLM/src/main.rs" }
            }
        }"#;

        let r1 = handle_pre_tool_payload(edit_payload, &cfg, Path::new("ecollm"), &tmp);
        let r2 = handle_pre_tool_payload(edit_payload, &cfg, Path::new("ecollm"), &tmp);
        let r3 = handle_pre_tool_payload(edit_payload, &cfg, Path::new("ecollm"), &tmp);
        assert_eq!(r1.decision, "allow");
        assert_eq!(r2.decision, "allow");
        assert_eq!(r3.decision, "deny");
        assert!(r3.reason.unwrap().contains("opencode_run"));

        // Artifact/config paths are never blocked
        let artifact_payload = r#"{
            "conversationId": "c-guard",
            "toolCall": {
                "name": "write_file",
                "args": { "Path": "C:/Users/example/.gemini/antigravity/brain/123/plan.md" }
            }
        }"#;
        let r_art = handle_pre_tool_payload(artifact_payload, &cfg, Path::new("ecollm"), &tmp);
        assert_eq!(r_art.decision, "allow");

        // PreInvocation resets turn_direct_edits on invocationNum == 0
        let pre_inv = r#"{"invocationNum": 0, "conversationId": "c-guard"}"#;
        let inv_out = handle_pre_invocation_payload(pre_inv, &tmp, &cfg);
        assert!(inv_out.contains("OpenCode Overlay"));

        let r_after_reset = handle_pre_tool_payload(edit_payload, &cfg, Path::new("ecollm"), &tmp);
        assert_eq!(r_after_reset.decision, "allow");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn pre_invocation_skips_nonzero_invocation_num() {
        let tmp = env::temp_dir().join(format!("ecollm_hook_test_{}", std::process::id()));
        let cfg = Config::default();
        let payload = r#"{"invocationNum": 2, "conversationId": "c1"}"#;
        assert_eq!(handle_pre_invocation_payload(payload, &tmp, &cfg), "{}");
    }

    #[test]
    fn pre_tool_denies_first_direct_edit_when_limit_is_zero() {
        let tmp = env::temp_dir().join(format!("ecollm_hook_limit0_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let fake_bin = tmp.join("fake_opencode.exe");
        fs::create_dir_all(&tmp).unwrap();
        fs::write(&fake_bin, "").unwrap();

        let mut cfg = Config::default();
        cfg.opencode.enabled = true;
        cfg.opencode.enforce_delegation = true;
        cfg.opencode.direct_edit_limit = 0;
        cfg.opencode.binary_path = Some(fake_bin.to_string_lossy().to_string());

        let edit_payload = r#"{
            "conversationId": "c-limit0",
            "toolCall": {
                "name": "edit_file",
                "args": { "Path": "d:/Projetos/EcoLLM/src/main.rs" }
            }
        }"#;

        let r1 = handle_pre_tool_payload(edit_payload, &cfg, Path::new("ecollm"), &tmp);
        assert_eq!(r1.decision, "deny");
        assert!(r1.reason.unwrap().contains("opencode_run"));

        // Artifact/config paths are still exempt
        let artifact_payload = r#"{
            "conversationId": "c-limit0",
            "toolCall": {
                "name": "write_file",
                "args": { "Path": "C:/Users/example/.gemini/antigravity/brain/123/plan.md" }
            }
        }"#;
        let r_art = handle_pre_tool_payload(artifact_payload, &cfg, Path::new("ecollm"), &tmp);
        assert_eq!(r_art.decision, "allow");

        let config_payload = r#"{
            "conversationId": "c-limit0",
            "toolCall": {
                "name": "write_file",
                "args": { "Path": "C:/Users/example/.gemini/config/settings.json" }
            }
        }"#;
        let r_cfg = handle_pre_tool_payload(config_payload, &cfg, Path::new("ecollm"), &tmp);
        assert_eq!(r_cfg.decision, "allow");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn pre_tool_allows_trivial_edits_and_429_cooldown_fallback() {
        let tmp = env::temp_dir().join(format!("ecollm_hook_resilience_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let fake_bin = tmp.join("fake_opencode.exe");
        fs::create_dir_all(&tmp).unwrap();
        fs::write(&fake_bin, "").unwrap();

        let mut cfg = Config::default();
        cfg.opencode.enabled = true;
        cfg.opencode.enforce_delegation = true;
        cfg.opencode.direct_edit_limit = 0;
        cfg.opencode.direct_edit_max_lines = 5;
        cfg.opencode.binary_path = Some(fake_bin.to_string_lossy().to_string());

        // Small 2-line edit should be allowed directly by smart threshold
        let small_edit = r#"{
            "conversationId": "c-res",
            "toolCall": {
                "name": "edit_file",
                "args": {
                    "Path": "d:/Projetos/EcoLLM/src/main.rs",
                    "Target": "let a = 1;\nlet b = 2;",
                    "Replacement": "let a = 10;\nlet b = 20;"
                }
            }
        }"#;
        let r_small = handle_pre_tool_payload(small_edit, &cfg, Path::new("ecollm"), &tmp);
        assert_eq!(r_small.decision, "allow");

        // Large 10-line write should be denied while OpenCode is healthy
        let big_write = r#"{
            "conversationId": "c-res",
            "toolCall": {
                "name": "write_file",
                "args": {
                    "Path": "d:/Projetos/EcoLLM/src/new.rs",
                    "Content": "1\n2\n3\n4\n5\n6\n7\n8\n9\n10"
                }
            }
        }"#;
        let r_big = handle_pre_tool_payload(big_write, &cfg, Path::new("ecollm"), &tmp);
        assert_eq!(r_big.decision, "deny");

        // Once 429 cooldown is recorded, even big writes are automatically allowed
        opencode::record_cooldown(&tmp, 120_000, "Free limit reached", None, Some(429)).unwrap();
        let r_cd = handle_pre_tool_payload(big_write, &cfg, Path::new("ecollm"), &tmp);
        assert_eq!(r_cd.decision, "allow");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn profiles_control_both_compression_and_delegation_and_recover_after_429() {
        let tmp = env::temp_dir().join(format!("ecollm_profiles_real_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let fake_bin = tmp.join("fake_opencode.exe");
        fs::write(&fake_bin, "").unwrap();

        let small_edit = r#"{
            "conversationId": "c-prof",
            "toolCall": {
                "name": "edit_file",
                "args": {
                    "Path": "d:/Projetos/EcoLLM/src/lib.rs",
                    "Target": "let x = 1;",
                    "Replacement": "let x = 2;"
                }
            }
        }"#;
        let big_write = r#"{
            "conversationId": "c-prof",
            "toolCall": {
                "name": "write_file",
                "args": {
                    "Path": "d:/Projetos/EcoLLM/src/big.rs",
                    "Content": "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n13\n14\n15\n16\n17\n18"
                }
            }
        }"#;
        let run_cmd = r#"{
            "conversationId": "c-prof",
            "toolCall": {
                "name": "run_command",
                "args": { "CommandLine": "git status" }
            }
        }"#;
        let pre_inv = r#"{"invocationNum": 0, "conversationId": "c-prof"}"#;

        let mut cfg = Config::default();
        cfg.opencode.enabled = true;
        cfg.opencode.binary_path = Some(fake_bin.to_string_lossy().to_string());

        // 1. Passthrough: no compression rewrite, no delegation deny, no OpenCode-First injection
        cfg.apply_profile(Profile::Passthrough);
        let r_pt_cmd = handle_pre_tool_payload(run_cmd, &cfg, Path::new("ecollm"), &tmp);
        assert_eq!(r_pt_cmd.decision, "allow");
        assert!(r_pt_cmd.overwrite.is_none());
        let r_pt_big = handle_pre_tool_payload(big_write, &cfg, Path::new("ecollm"), &tmp);
        assert_eq!(r_pt_big.decision, "allow");
        let inv_pt = handle_pre_invocation_payload(pre_inv, &tmp, &cfg);
        assert!(!inv_pt.contains("OpenCode-First is ACTIVE"));

        // 2. Balanced: rewrites run_command, allows trivial 1-line edit, denies >15-line write
        cfg.apply_profile(Profile::Balanced);
        let r_bal_cmd = handle_pre_tool_payload(run_cmd, &cfg, Path::new("ecollm"), &tmp);
        assert!(r_bal_cmd.overwrite.is_some());
        let r_bal_small = handle_pre_tool_payload(small_edit, &cfg, Path::new("ecollm"), &tmp);
        assert_eq!(r_bal_small.decision, "allow");
        let r_bal_big = handle_pre_tool_payload(big_write, &cfg, Path::new("ecollm"), &tmp);
        assert_eq!(r_bal_big.decision, "deny");
        assert!(r_bal_big.reason.unwrap().contains("profile=balanced"));

        // 3. Aggressive: denies even 1-line edit strictly
        cfg.apply_profile(Profile::Aggressive);
        let r_agg_small = handle_pre_tool_payload(small_edit, &cfg, Path::new("ecollm"), &tmp);
        assert_eq!(r_agg_small.decision, "deny");
        assert!(r_agg_small.reason.unwrap().contains("profile=aggressive"));

        // 4. Post-429 recovery in PreInvocation: re-announces OpenCode-First once cooldown expires
        let inv_initial = handle_pre_invocation_payload(pre_inv, &tmp, &cfg);
        assert!(inv_initial.contains("OpenCode-First is ACTIVE"));

        opencode::record_cooldown(&tmp, 120_000, "Free limit reached", None, Some(429)).unwrap();
        let inv_cd = handle_pre_invocation_payload(pre_inv, &tmp, &cfg);
        assert!(inv_cd.contains("OpenCode is in quota cooldown"));

        opencode::clear_cooldown(&tmp).unwrap();
        let inv_recovered = handle_pre_invocation_payload(pre_inv, &tmp, &cfg);
        assert!(inv_recovered.contains("OpenCode cooldown expired — OpenCode-First is ACTIVE again"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
