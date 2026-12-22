pub mod client;
pub mod parser;
pub mod quota_guard;
pub mod router;
pub mod stats;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[allow(unused_imports)]
pub use client::{
    build_opencode_command, delegate_task, detect_opencode, format_delegate_report, get_status,
    has_opencode_binary, is_server_reachable, parse_host_port, parse_semver, probe_service_status,
    probe_version, start_service_if_v2,
};
#[allow(unused_imports)]
pub use parser::{
    is_stale_session_error, parse_ndjson_events, parse_ndjson_events_detailed,
    preserve_summary_with_index,
};
#[allow(unused_imports)]
pub use quota_guard::{
    active_cooldown, clear_cooldown, cooldown_path, detect_quota_error, get_health_snapshot,
    load_cooldown, record_cooldown, save_cooldown, CooldownState, OpenCodeHealthSnapshot,
};
#[allow(unused_imports)]
pub use router::{build_run_args, resolve_model_for_complexity};
#[allow(unused_imports)]
pub use stats::{fetch_today_stats, parse_opencode_stats_json};

#[derive(Debug, Clone)]
pub struct DetectedOpenCode {
    pub path: PathBuf,
    pub version: Option<String>,
    pub semver: Option<(u32, u32, u32)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenCodeStatus {
    pub installed: bool,
    pub enabled: bool,
    pub binary_path: Option<String>,
    pub version: Option<String>,
    pub major_version: Option<u32>,
    pub service_running: bool,
    pub server_url: Option<String>,
    pub server_reachable: bool,
    pub model: Option<String>,
    pub model_fast: Option<String>,
    pub model_deep: Option<String>,
    pub agent: Option<String>,
    pub auto_approve: bool,
    pub continue_session: bool,
    pub archived: bool,
    pub workspace_session: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DelegateOptions {
    pub task: String,
    pub dir: Option<String>,
    pub model: Option<String>,
    pub complexity: Option<String>,
    pub session_id: Option<String>,
    pub continue_session: Option<bool>,
    pub new_session: bool,
    pub worktree: Option<String>,
    pub archived: Option<bool>,
    pub fork: bool,
    pub files: Vec<String>,
    pub context: Option<String>,
    pub constraints: Vec<String>,
    pub expected_outputs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DelegateResult {
    pub ok: bool,
    pub exit_code: i32,
    pub transport: String,
    pub session_id: Option<String>,
    pub duration_ms: u64,
    pub summary: String,
    pub changed_files: String,
    pub raw_cache_id: Option<String>,
    pub raw_tokens: usize,
    pub summary_tokens: usize,
    pub tool_actions: Vec<String>,
    pub files_touched: Vec<String>,
    pub errors: Vec<String>,
    pub handoff_recorded: bool,
    pub session_recovered: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ParsedOpenCodeOutput {
    pub session_id: Option<String>,
    pub text: String,
    pub tool_actions: Vec<String>,
    pub files_touched: Vec<String>,
    pub commands_run: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OpenCodeModelUsage {
    pub id: String,
    pub provider_id: String,
    pub steps: usize,
    pub input_tokens: usize,
    pub output_tokens: usize,
    pub reasoning_tokens: usize,
    pub cache_read_tokens: usize,
    pub cost: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OpenCodeTodayStats {
    pub available: bool,
    pub sessions: usize,
    pub prompts: usize,
    pub steps: usize,
    pub input_tokens: usize,
    pub output_tokens: usize,
    pub reasoning_tokens: usize,
    pub cache_read_tokens: usize,
    pub cache_write_tokens: usize,
    pub total_active_tokens: usize,
    pub cost: f64,
    pub models: Vec<OpenCodeModelUsage>,
}

fn sessions_path(data_dir: &Path) -> PathBuf {
    data_dir.join("opencode_sessions.json")
}

pub(crate) fn normalize_dir_key(dir: &Path) -> String {
    fs::canonicalize(dir)
        .unwrap_or_else(|_| dir.to_path_buf())
        .to_string_lossy()
        .to_string()
}

pub fn load_sessions(data_dir: &Path) -> HashMap<String, String> {
    fs::read_to_string(sessions_path(data_dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_session(data_dir: &Path, dir: &Path, session_id: &str) {
    if session_id.trim().is_empty() {
        return;
    }
    let mut map = load_sessions(data_dir);
    map.insert(normalize_dir_key(dir), session_id.trim().to_string());
    if fs::create_dir_all(data_dir).is_ok() {
        if let Ok(json) = serde_json::to_string_pretty(&map) {
            let _ = fs::write(sessions_path(data_dir), json);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::opencode::parser::build_readable_cache_log;
    use std::env;

    #[test]
    fn parses_semver_variants() {
        assert_eq!(parse_semver("opencode v2.5.1"), Some((2, 5, 1)));
        assert_eq!(parse_semver("1.18.21"), Some((1, 18, 21)));
        assert_eq!(parse_semver("unknown"), None);
    }

    #[test]
    fn builds_v2_args_with_worktree_archived_fork_files_and_complexity() {
        let mut cfg = Config::default();
        cfg.opencode.model = Some("anthropic/claude-sonnet-4".to_string());
        cfg.opencode.model_fast = Some("openai/gpt-5-mini#minimal".to_string());
        cfg.opencode.model_deep = Some("anthropic/claude-opus-4#high".to_string());
        cfg.opencode.server_url = Some("http://127.0.0.1:4096".to_string());

        let opts = DelegateOptions {
            task: "refactor module".to_string(),
            dir: None,
            model: None,
            complexity: Some("deep".to_string()),
            session_id: None,
            continue_session: Some(true),
            new_session: false,
            worktree: Some("feat-x".to_string()),
            archived: Some(true),
            fork: true,
            files: vec!["src/main.rs".to_string()],
            context: None,
            constraints: Vec::new(),
            expected_outputs: Vec::new(),
        };

        let (args, transport) = build_run_args(&opts, &cfg, Path::new("."), 2, Some("ses_1"));
        assert!(transport.starts_with("v2-server"));
        assert!(args.contains(&"--server".to_string()));
        assert!(args.contains(&"--archived".to_string()));
        assert!(args.contains(&"--worktree=feat-x".to_string()));
        assert!(args.contains(&"--fork".to_string()));
        assert!(args.contains(&"-f".to_string()));
        assert!(args.contains(&"src/main.rs".to_string()));
        assert!(args.contains(&"anthropic/claude-opus-4#high".to_string()));
        assert!(!args.contains(&"--dir".to_string()));
        assert!(!args.contains(&"--attach".to_string()));
    }

    #[test]
    fn builds_v1_fallback_args() {
        let cfg = Config::default();
        let opts = DelegateOptions {
            task: "check tests".to_string(),
            dir: None,
            model: None,
            complexity: None,
            session_id: None,
            continue_session: None,
            new_session: false,
            worktree: None,
            archived: None,
            fork: false,
            files: vec![],
            context: None,
            constraints: Vec::new(),
            expected_outputs: Vec::new(),
        };
        let (args, transport) = build_run_args(&opts, &cfg, Path::new("."), 1, None);
        assert_eq!(transport, "v1-headless");
        assert!(args.contains(&"--dir".to_string()));
        assert!(!args.contains(&"--archived".to_string()));
    }

    #[test]
    fn parses_ndjson_events_and_session_id() {
        let raw = r#"{"type":"step_start","sessionID":"ses_abc123"}
{"type":"text","sessionID":"ses_abc123","part":{"text":"Implemented feature X and all tests pass."}}
{"type":"step_finish","sessionID":"ses_abc123"}"#;

        let (sid, text) = parse_ndjson_events(raw);
        assert_eq!(sid.as_deref(), Some("ses_abc123"));
        assert_eq!(text, "Implemented feature X and all tests pass.");
    }

    #[test]
    fn saves_and_loads_workspace_session() {
        let tmp = env::temp_dir().join(format!("ecollm_oc_sess_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        save_session(&tmp, Path::new("."), "ses_xyz");
        let loaded = load_sessions(&tmp);
        assert_eq!(
            loaded
                .get(&normalize_dir_key(Path::new(".")))
                .map(String::as_str),
            Some("ses_xyz")
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parses_opencode_stats_json() {
        let raw = r#"{
  "sessions": 3,
  "prompts": 12,
  "steps": 44,
  "cost": 1.2345,
  "tokens": {
    "input": 120000,
    "output": 45000,
    "reasoning": 8000,
    "cache": { "read": 30000, "write": 5000 }
  },
  "models": [
    {
      "model": { "id": "claude-sonnet-4", "providerID": "anthropic" },
      "steps": 30,
      "cost": 0.9,
      "tokens": {
        "input": 100000,
        "output": 35000,
        "reasoning": 5000,
        "cache": { "read": 20000, "write": 3000 }
      }
    },
    {
      "model": { "id": "gpt-5-mini", "providerID": "openai" },
      "steps": 14,
      "cost": 0.3345,
      "tokens": {
        "input": 20000,
        "output": 10000,
        "reasoning": 3000,
        "cache": { "read": 10000, "write": 2000 }
      }
    }
  ]
}"#;

        let stats = parse_opencode_stats_json(raw);
        assert!(stats.available);
        assert_eq!(stats.sessions, 3);
        assert_eq!(stats.prompts, 12);
        assert_eq!(stats.steps, 44);
        assert_eq!(stats.input_tokens, 120000);
        assert_eq!(stats.output_tokens, 45000);
        assert_eq!(stats.reasoning_tokens, 8000);
        assert_eq!(stats.cache_read_tokens, 30000);
        assert_eq!(stats.cache_write_tokens, 5000);
        assert_eq!(stats.total_active_tokens, 173000);
        assert!((stats.cost - 1.2345).abs() < 0.0001);
        assert_eq!(stats.models.len(), 2);
        assert_eq!(stats.models[0].id, "claude-sonnet-4");
        assert_eq!(stats.models[0].provider_id, "anthropic");
        assert_eq!(stats.models[0].input_tokens, 100000);
        assert_eq!(stats.models[0].cache_read_tokens, 20000);
        assert_eq!(stats.models[1].output_tokens, 10000);
    }

    #[test]
    fn parses_ndjson_tool_calls_files_and_errors() {
        let raw = r#"{"type":"step_start","sessionID":"ses_tool1"}
{"type":"tool_use","sessionID":"ses_tool1","part":{"type":"tool","tool":"read","state":{"status":"completed","input":{"filePath":"src/main.rs"}}}}
{"type":"tool_use","sessionID":"ses_tool1","part":{"type":"tool","tool":"bash","state":{"status":"completed","input":{"command":"cargo test -q"}}}}
{"type":"tool_use","sessionID":"ses_tool1","part":{"type":"tool","tool":"edit","state":{"status":"error","input":{"filePath":"src/lib.rs"},"error":{"message":"oldString not found"}}}}
{"type":"text","sessionID":"ses_tool1","part":{"type":"text","text":"Done with fixes."}}
{"type":"error","sessionID":"ses_tool1","error":{"message":"rate limit warning"}}"#;

        let parsed = parse_ndjson_events_detailed(raw);
        assert_eq!(parsed.session_id.as_deref(), Some("ses_tool1"));
        assert!(parsed.text.contains("Done with fixes."));
        assert!(parsed.files_touched.iter().any(|f| f == "src/main.rs"));
        assert!(parsed.files_touched.iter().any(|f| f == "src/lib.rs"));
        assert!(parsed.commands_run.iter().any(|c| c.contains("cargo test")));
        assert!(parsed
            .tool_actions
            .iter()
            .any(|a| a.contains("read") && a.contains("src/main.rs")));
        assert!(parsed
            .tool_actions
            .iter()
            .any(|a| a.contains("bash") && a.contains("cargo test")));
        assert!(parsed
            .errors
            .iter()
            .any(|e| e.contains("oldString not found")));
        assert!(parsed
            .errors
            .iter()
            .any(|e| e.contains("rate limit warning")));
    }

    #[test]
    fn preserves_head_and_tail_with_section_index() {
        let mut text = String::from("# Intro\nThis is the beginning.\n\n");
        for i in 0..80 {
            text.push_str(&format!("middle line {i} filler content to grow the body\n"));
        }
        text.push_str("\n## Middle Section\nMore details here.\n\n");
        for i in 0..80 {
            text.push_str(&format!("more middle {i} filler\n"));
        }
        text.push_str("\n**Final Notes**\nTail conclusion stays visible.\n");

        let out = preserve_summary_with_index(&text, 600);
        assert!(out.starts_with("# Intro"));
        assert!(out.contains("Tail conclusion stays visible."));
        assert!(out.contains("chars omitted"));
        assert!(out.contains("sections:"));
        assert!(out.contains("full log: ecollm raw <id>"));
        assert!(out.contains("Middle Section") || out.contains("Final Notes"));
        assert!(out.chars().count() < text.chars().count());
    }

    #[test]
    fn builds_readable_cache_log_without_losing_data() {
        let summary = "Assistant said hello.";
        let raw = r#"{"type":"text","part":{"text":"Assistant said hello."}}"#;
        let actions = vec!["read: src/main.rs [completed]".to_string()];
        let errors = vec!["edit: oldString not found".to_string()];
        let git = "status:\n M src/main.rs\n\ndiff --stat:\n src/main.rs | 2 +-";

        let log = build_readable_cache_log(summary, raw, &actions, &errors, git);
        assert!(log.contains("=== SUMMARY / ASSISTANT OUTPUT ==="));
        assert!(log.contains("Assistant said hello."));
        assert!(log.contains("=== TOOL ACTIONS ==="));
        assert!(log.contains("read: src/main.rs [completed]"));
        assert!(log.contains("=== ERRORS ==="));
        assert!(log.contains("oldString not found"));
        assert!(log.contains("=== GIT STATUS & DIFF STAT ==="));
        assert!(log.contains("M src/main.rs"));
        assert!(log.contains("diff --stat:"));
        assert!(log.contains("=== RAW OUTPUT / NDJSON ==="));
        assert!(log.contains(raw));
    }

    #[test]
    fn detects_stale_session_error_for_recovery() {
        assert!(is_stale_session_error("Error: session ses_abc not found"));
        assert!(is_stale_session_error(
            "Session ID is invalid or does not exist"
        ));
        assert!(is_stale_session_error("unknown session: ses_123"));
        assert!(is_stale_session_error("No such session"));
        assert!(!is_stale_session_error(
            "compilation error: missing semicolon"
        ));
        assert!(!is_stale_session_error("not found: file.rs"));
        assert!(!is_stale_session_error(""));
    }

    #[test]
    fn detects_429_quota_error_and_persists_cooldown() {
        let raw = r#"{"type":"error","error":{"type":"provider.free-limit","message":"Free usage limit reached.","status":429,"retryAfterMs":3779000}}"#;
        let detected = detect_quota_error(raw, &[]).expect("should detect 429");
        assert_eq!(detected.0, 3779000);
        assert_eq!(detected.2, Some(429));

        let tmp = env::temp_dir().join(format!("ecollm_cd_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        record_cooldown(&tmp, 120_000, "Free limit", Some("m1".into()), Some(429)).unwrap();
        let (st, rem) = active_cooldown(&tmp).expect("active cooldown");
        assert!(rem > 60 && rem <= 120);
        assert_eq!(st.model.as_deref(), Some("m1"));
        clear_cooldown(&tmp).unwrap();
        assert!(active_cooldown(&tmp).is_none());
        let _ = fs::remove_dir_all(&tmp);
    }
}
