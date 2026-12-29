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
    _data_dir: &Path,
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

    // Passthrough profile disables terminal compression.
    if cfg.profile == Profile::Passthrough {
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

    // Quota indicator aligned with `ecollm gauge --json` (5h rolling window + mode)
    let snapshot = metrics::build_gauge_snapshot_readonly(cfg, &stats, None, data_dir);
    let fuel_msg = format_quota_fuel_msg(&snapshot);

    let state_path = resolve_state_path(&input.artifact_directory_path, data_dir);
    let mut all_states = load_all_states(&state_path);

    let conv_key = if input.conversation_id.is_empty() {
        "default".to_string()
    } else {
        input.conversation_id.clone()
    };
    let mut state = all_states.remove(&conv_key).unwrap_or_default();

    let mut user_parts: Vec<String> = Vec::new();
    let mut model_msgs: Vec<String> = Vec::new();
    user_parts.push(fuel_msg);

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

fn format_quota_fuel_msg(snapshot: &metrics::GaugeSnapshot) -> String {
    if snapshot.agy_mode == "tokens_reais" || snapshot.daily_quota_tokens == 0 {
        return format!(
            "EcoLLM Tokens 📊 ~{}k usados ({}h)",
            snapshot.today_antigravity_used_tokens / 1000,
            snapshot.agy_window_hours
        );
    }
    let fuel_emoji = match snapshot.zone.as_str() {
        "green" => "🟢",
        "amber" => "🟡",
        _ => "🔴",
    };
    let reset_suffix = snapshot
        .agy_resets_in
        .as_deref()
        .map(|r| format!(", reset em {}", r))
        .unwrap_or_default();
    format!(
        "EcoLLM Quota {} {:.0}% restante (~{}k/{}k usados na janela {}h{})",
        fuel_emoji,
        snapshot.remaining_percent,
        snapshot.today_antigravity_used_tokens / 1000,
        snapshot.daily_quota_tokens / 1000,
        snapshot.agy_window_hours,
        reset_suffix
    )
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
    fn pre_invocation_skips_nonzero_invocation_num() {
        let tmp = env::temp_dir().join(format!("ecollm_hook_test_{}", std::process::id()));
        let cfg = Config::default();
        let payload = r#"{"invocationNum": 2, "conversationId": "c1"}"#;
        assert_eq!(handle_pre_invocation_payload(payload, &tmp, &cfg), "{}");
    }

    #[test]
    fn passthrough_disables_compression_rewrite() {
        let tmp = env::temp_dir().join(format!("ecollm_hook_pt_mode_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let run_cmd = r#"{
            "conversationId": "c-prof",
            "toolCall": {
                "name": "run_command",
                "args": { "CommandLine": "git status" }
            }
        }"#;

        let mut cfg = Config::default();
        cfg.apply_profile(Profile::Passthrough);
        let r_pt = handle_pre_tool_payload(run_cmd, &cfg, Path::new("ecollm"), &tmp);
        assert_eq!(r_pt.decision, "allow");
        assert!(r_pt.overwrite.is_none());

        cfg.apply_profile(Profile::Aggressive);
        let r_agg = handle_pre_tool_payload(run_cmd, &cfg, Path::new("ecollm"), &tmp);
        assert_eq!(r_agg.decision, "allow");
        assert!(r_agg.overwrite.is_some());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn quota_fuel_msg_matches_gauge_modes() {
        let mut cfg = Config::default();
        let mut summary = metrics::StatsSummary::default();
        summary.today_compressed_tokens = 4_675_000;

        // tokens_reais mode (daily_quota_tokens == 0)
        cfg.daily_quota_tokens = 0;
        cfg.agy_quota_calibrated = false;
        let snap_real = metrics::build_gauge_snapshot_with_sources(&cfg, &summary, 1, 4_675_000);
        let msg_real = format_quota_fuel_msg(&snap_real);
        assert_eq!(msg_real, "EcoLLM Tokens 📊 ~4675k usados (5h)");

        // calibrated green zone
        cfg.daily_quota_tokens = 9_568_745;
        cfg.agy_quota_calibrated = true;
        let mut snap_green =
            metrics::build_gauge_snapshot_with_sources(&cfg, &summary, 1, 4_675_000);
        snap_green.agy_resets_in = Some("3h 1m".to_string());
        let msg_green = format_quota_fuel_msg(&snap_green);
        assert_eq!(
            msg_green,
            "EcoLLM Quota 🟢 51% restante (~4675k/9568k usados na janela 5h, reset em 3h 1m)"
        );

        // calibrated amber zone
        let mut snap_amber = snap_green.clone();
        snap_amber.zone = "amber".to_string();
        snap_amber.remaining_percent = 30.0;
        assert!(format_quota_fuel_msg(&snap_amber).starts_with("EcoLLM Quota 🟡 30% restante"));

        // calibrated red zone
        let mut snap_red = snap_green;
        snap_red.zone = "red".to_string();
        snap_red.remaining_percent = 10.0;
        assert!(format_quota_fuel_msg(&snap_red).starts_with("EcoLLM Quota 🔴 10% restante"));
    }
}
