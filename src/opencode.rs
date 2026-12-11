use crate::cache;
use crate::config::{load_config, resolve_data_dir, Config};
use crate::filters::ansi;
use crate::metrics::{self, MetricEntry};
use crate::tokens;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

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

fn normalize_dir_key(dir: &Path) -> String {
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

pub fn build_opencode_command(bin: &Path, args: &[String]) -> Command {
    let ext = bin
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    #[cfg(windows)]
    {
        if ext == "ps1" {
            let mut cmd = Command::new("powershell.exe");
            cmd.args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ]);
            cmd.arg(bin);
            cmd.args(args);
            return cmd;
        }
        if ext == "cmd" || ext == "bat" {
            let mut cmd = Command::new("cmd.exe");
            cmd.args(["/C"]);
            cmd.arg(bin);
            cmd.args(args);
            return cmd;
        }
    }

    let _ = ext;
    let mut cmd = Command::new(bin);
    cmd.args(args);
    cmd
}

pub fn parse_semver(version_str: &str) -> Option<(u32, u32, u32)> {
    for token in version_str.split(|c: char| !(c.is_ascii_digit() || c == '.')) {
        let trimmed = token.trim_matches('.');
        if trimmed.is_empty() {
            continue;
        }
        let parts: Vec<&str> = trimmed.split('.').collect();
        if parts.len() >= 2 {
            if let (Ok(maj), Ok(min)) = (parts[0].parse::<u32>(), parts[1].parse::<u32>()) {
                let patch = parts.get(2).and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
                return Some((maj, min, patch));
            }
        }
    }
    None
}

fn collect_candidate_binaries() -> Vec<PathBuf> {
    let mut raw_candidates = Vec::new();

    #[cfg(windows)]
    {
        // Prefer native shims / desktop CLI / scoop first
        if let Ok(up) = env::var("USERPROFILE") {
            let u = PathBuf::from(&up);
            raw_candidates.push(u.join("scoop").join("shims").join("opencode.exe"));
            raw_candidates.push(u.join("scoop").join("apps").join("opencode").join("current").join("opencode.exe"));
            raw_candidates.push(u.join(".opencode").join("bin").join("opencode.exe"));
            raw_candidates.push(u.join("AppData").join("Roaming").join("npm").join("opencode.cmd"));
        }
        if let Ok(local) = env::var("LOCALAPPDATA") {
            let l = PathBuf::from(&local);
            raw_candidates.push(
                l.join("Programs")
                    .join("@opencode-aidesktop")
                    .join("resources")
                    .join("opencode-cli.exe"),
            );
            raw_candidates.push(l.join("opencode").join("opencode.exe"));
        }
        if let Ok(path_var) = env::var("PATH") {
            for dir in env::split_paths(&path_var) {
                for name in ["opencode.exe", "opencode.cmd", "opencode.ps1", "opencode.bat"] {
                    raw_candidates.push(dir.join(name));
                }
            }
        }
    }

    #[cfg(not(windows))]
    {
        if let Ok(home) = env::var("HOME") {
            let h = PathBuf::from(home);
            raw_candidates.push(h.join(".opencode").join("bin").join("opencode"));
            raw_candidates.push(h.join(".local").join("bin").join("opencode"));
        }
        raw_candidates.push(PathBuf::from("/usr/local/bin/opencode"));
        if let Ok(path_var) = env::var("PATH") {
            for dir in env::split_paths(&path_var) {
                raw_candidates.push(dir.join("opencode"));
            }
        }
    }

    let mut seen = HashSet::new();
    let mut existing = Vec::new();
    for c in raw_candidates {
        if !c.is_file() {
            continue;
        }
        let canon = fs::canonicalize(&c).unwrap_or_else(|_| c.clone());
        if seen.insert(canon) {
            existing.push(c);
        }
    }
    existing
}

fn ext_priority(path: &Path) -> u8 {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "exe" | "" => 3,
        "cmd" | "bat" => 2,
        _ => 1,
    }
}

pub fn probe_version(bin: &Path) -> Option<String> {
    let args = vec!["--version".to_string()];
    let out = build_opencode_command(bin, &args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .map(|s| s.to_string())
}

pub fn detect_opencode(cfg: &Config) -> Option<DetectedOpenCode> {
    if let Some(ref custom) = cfg.opencode.binary_path {
        let p = PathBuf::from(custom.trim());
        if p.is_file() {
            let version = probe_version(&p);
            let semver = version.as_deref().and_then(parse_semver);
            return Some(DetectedOpenCode {
                path: p,
                version,
                semver,
            });
        }
    }

    let candidates = collect_candidate_binaries();
    if candidates.is_empty() {
        return None;
    }

    let mut detected: Vec<DetectedOpenCode> = candidates
        .into_iter()
        .map(|path| {
            let version = probe_version(&path);
            let semver = version.as_deref().and_then(parse_semver);
            DetectedOpenCode {
                path,
                version,
                semver,
            }
        })
        .collect();

    // Pick highest semver; tie-break by native binary extension (.exe > .cmd > .ps1)
    detected.sort_by(|a, b| {
        b.semver
            .unwrap_or((0, 0, 0))
            .cmp(&a.semver.unwrap_or((0, 0, 0)))
            .then_with(|| ext_priority(&b.path).cmp(&ext_priority(&a.path)))
    });

    detected.into_iter().next()
}

/// Fast zero-spawn check for whether an OpenCode binary exists on this machine.
/// Safe to call inside synchronous PreToolUse / PreInvocation hooks (<5ms).
pub fn has_opencode_binary(cfg: &Config) -> bool {
    if let Some(ref custom) = cfg.opencode.binary_path {
        if Path::new(custom.trim()).is_file() {
            return true;
        }
    }
    !collect_candidate_binaries().is_empty()
}

/// Best-effort start of the native OpenCode v2 background service if not already running.
pub fn start_service_if_v2(cfg: &Config) -> bool {
    let Some(detected) = detect_opencode(cfg) else {
        return false;
    };
    let major = detected.semver.map(|v| v.0).unwrap_or(0);
    if major < 2 {
        return false;
    }
    if probe_service_status(&detected.path) {
        return true;
    }
    let args = vec!["service".to_string(), "start".to_string()];
    let Ok(out) = build_opencode_command(&detected.path, &args).output() else {
        return false;
    };
    out.status.success() || probe_service_status(&detected.path)
}

pub fn parse_host_port(server_url: &str) -> Option<(String, u16)> {
    let without_scheme = server_url
        .trim()
        .strip_prefix("http://")
        .or_else(|| server_url.trim().strip_prefix("https://"))
        .unwrap_or(server_url.trim());
    let host_port = without_scheme.split('/').next()?.trim();
    if let Some((host, port_str)) = host_port.rsplit_once(':') {
        let port = port_str.parse::<u16>().ok()?;
        let clean_host = host.trim_matches(|c| c == '[' || c == ']');
        if !clean_host.is_empty() {
            return Some((clean_host.to_string(), port));
        }
    }
    None
}

pub fn is_server_reachable(server_url: &str) -> bool {
    let Some((host, port)) = parse_host_port(server_url) else {
        return false;
    };
    let Ok(addrs) = (host.as_str(), port).to_socket_addrs() else {
        return false;
    };
    let timeout = Duration::from_millis(150);
    for addr in addrs {
        if TcpStream::connect_timeout(&addr, timeout).is_ok() {
            return true;
        }
    }
    false
}

pub fn probe_service_status(bin: &Path) -> bool {
    let args = vec!["service".to_string(), "status".to_string()];
    let Ok(out) = build_opencode_command(bin, &args).output() else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .to_ascii_lowercase();
    combined.contains("running") && !combined.contains("not running")
}

pub fn get_status(workspace_dir: Option<&Path>) -> OpenCodeStatus {
    let data_dir = resolve_data_dir();
    let cfg = load_config(&data_dir);
    let detected = detect_opencode(&cfg);
    let major_version = detected.as_ref().and_then(|d| d.semver.map(|v| v.0));
    let service_running = match (&detected, major_version) {
        (Some(d), Some(maj)) if maj >= 2 => probe_service_status(&d.path),
        _ => false,
    };
    let server_reachable = cfg
        .opencode
        .server_url
        .as_deref()
        .is_some_and(is_server_reachable);

    let workspace_session = workspace_dir.and_then(|d| {
        let sessions = load_sessions(&data_dir);
        sessions.get(&normalize_dir_key(d)).cloned()
    });

    OpenCodeStatus {
        installed: detected.is_some(),
        enabled: cfg.opencode.enabled,
        binary_path: detected
            .as_ref()
            .map(|d| d.path.to_string_lossy().to_string()),
        version: detected.and_then(|d| d.version),
        major_version,
        service_running,
        server_url: cfg.opencode.server_url,
        server_reachable,
        model: cfg.opencode.model,
        model_fast: cfg.opencode.model_fast,
        model_deep: cfg.opencode.model_deep,
        agent: cfg.opencode.agent,
        auto_approve: cfg.opencode.auto_approve,
        continue_session: cfg.opencode.continue_session,
        archived: cfg.opencode.archived,
        workspace_session,
    }
}

pub fn resolve_model_for_complexity<'a>(
    opts: &'a DelegateOptions,
    cfg: &'a Config,
) -> Option<&'a str> {
    if let Some(ref m) = opts.model {
        let t = m.trim();
        if !t.is_empty() {
            return Some(t);
        }
    }
    if let Some(ref comp) = opts.complexity {
        match comp.trim().to_ascii_lowercase().as_str() {
            "fast" => {
                if let Some(ref m) = cfg.opencode.model_fast {
                    if !m.trim().is_empty() {
                        return Some(m.trim());
                    }
                }
            }
            "deep" => {
                if let Some(ref m) = cfg.opencode.model_deep {
                    if !m.trim().is_empty() {
                        return Some(m.trim());
                    }
                }
            }
            _ => {}
        }
    }
    cfg.opencode
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub fn build_run_args(
    opts: &DelegateOptions,
    cfg: &Config,
    work_dir: &Path,
    major_version: u32,
    saved_session: Option<&str>,
) -> (Vec<String>, String) {
    let mut args = vec!["run".to_string(), "--format".to_string(), "json".to_string()];

    let transport = if major_version >= 2 {
        if let Some(ref url) = cfg.opencode.server_url {
            if !url.trim().is_empty() {
                args.push("--server".to_string());
                args.push(url.trim().to_string());
                format!("v2-server ({})", url.trim())
            } else {
                "v2-service (native)".to_string()
            }
        } else {
            "v2-service (native)".to_string()
        }
    } else if let Some(ref url) = cfg.opencode.server_url {
        if !url.trim().is_empty() && is_server_reachable(url) {
            args.push("--attach".to_string());
            args.push(url.trim().to_string());
            args.push("--dir".to_string());
            args.push(work_dir.to_string_lossy().to_string());
            format!("v1-attach ({})", url.trim())
        } else {
            args.push("--dir".to_string());
            args.push(work_dir.to_string_lossy().to_string());
            "v1-headless".to_string()
        }
    } else {
        args.push("--dir".to_string());
        args.push(work_dir.to_string_lossy().to_string());
        "v1-headless".to_string()
    };

    if cfg.opencode.auto_approve {
        args.push("--auto".to_string());
    }

    if major_version >= 2 {
        let use_archived = opts.archived.unwrap_or(cfg.opencode.archived);
        if use_archived {
            args.push("--archived".to_string());
        }
        if let Some(ref wt) = opts.worktree {
            let trimmed = wt.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
                args.push("--worktree".to_string());
            } else {
                args.push(format!("--worktree={trimmed}"));
            }
        }
    }

    if let Some(model) = resolve_model_for_complexity(opts, cfg) {
        args.push("-m".to_string());
        args.push(model.to_string());
    }

    if let Some(ref agent) = cfg.opencode.agent {
        if !agent.trim().is_empty() {
            args.push("--agent".to_string());
            args.push(agent.trim().to_string());
        }
    }

    let should_continue = opts
        .continue_session
        .unwrap_or(cfg.opencode.continue_session);
    if !opts.new_session {
        if let Some(ref explicit_sid) = opts.session_id {
            if !explicit_sid.trim().is_empty() {
                args.push("-s".to_string());
                args.push(explicit_sid.trim().to_string());
            }
        } else if should_continue {
            if let Some(sid) = saved_session {
                args.push("-s".to_string());
                args.push(sid.to_string());
            }
        }
    }

    if opts.fork {
        args.push("--fork".to_string());
    }

    for f in &opts.files {
        let trimmed = f.trim();
        if !trimmed.is_empty() {
            args.push("-f".to_string());
            args.push(trimmed.to_string());
        }
    }

    args.push(opts.task.clone());
    (args, transport)
}

fn push_unique(target: &mut Vec<String>, value: &str) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return;
    }
    if !target.iter().any(|v| v == trimmed) {
        target.push(trimmed.to_string());
    }
}

fn json_str(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn truncate_for_log(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push_str("...");
    out
}

fn extract_tool_detail(input: &Value) -> (Option<String>, Option<String>) {
    let file = json_str(input, "filePath")
        .or_else(|| json_str(input, "file_path"))
        .or_else(|| json_str(input, "path"));
    let command = json_str(input, "command").or_else(|| json_str(input, "CommandLine"));
    if let Some(f) = file {
        (Some(f), None)
    } else if let Some(c) = command {
        (None, Some(c))
    } else {
        (None, None)
    }
}

pub fn parse_ndjson_events_detailed(raw: &str) -> ParsedOpenCodeOutput {
    let mut out = ParsedOpenCodeOutput::default();
    let mut any_text = String::new();
    let mut last_text: Option<String> = None;
    let mut saw_json = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.starts_with('{') {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        saw_json = true;

        if out.session_id.is_none() {
            out.session_id = val
                .get("sessionID")
                .or_else(|| val.get("sessionId"))
                .or_else(|| val.get("session_id"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
        }

        if let Some(err) = val.get("error") {
            let msg = err
                .as_str()
                .map(|s| s.to_string())
                .or_else(|| json_str(err, "message"))
                .or_else(|| json_str(err, "name"))
                .or_else(|| {
                    err.get("data")
                        .and_then(|d| d.get("message"))
                        .and_then(|m| m.as_str())
                        .map(|s| s.to_string())
                })
                .unwrap_or_else(|| truncate_for_log(&err.to_string(), 240));
            push_unique(&mut out.errors, &msg);
        }

        let event_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let part = val.get("part");
        let part_type = part
            .and_then(|p| p.get("type"))
            .and_then(|v| v.as_str())
            .unwrap_or("");

        // Tool events (v2 NDJSON): type == "tool_call"/"tool_use" or part.type == "tool"
        let tool_name = val
            .get("tool")
            .and_then(|v| v.as_str())
            .or_else(|| part.and_then(|p| p.get("tool")).and_then(|v| v.as_str()))
            .map(|s| s.to_string());
        let is_tool_event = event_type == "tool_call"
            || event_type == "tool_use"
            || part_type == "tool"
            || part_type == "tool_use"
            || part_type == "tool_call"
            || tool_name.is_some();

        if is_tool_event {
            let name = tool_name.unwrap_or_else(|| "tool".to_string());
            let state = part.and_then(|p| p.get("state")).or_else(|| val.get("state"));
            let status = state
                .and_then(|s| s.get("status"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let input = state
                .and_then(|s| s.get("input"))
                .or_else(|| val.get("input"))
                .or_else(|| part.and_then(|p| p.get("input")))
                .cloned()
                .unwrap_or(Value::Null);
            let (file, command) = extract_tool_detail(&input);
            if let Some(f) = file.clone() {
                push_unique(&mut out.files_touched, &f);
            }
            if let Some(c) = command.clone() {
                push_unique(&mut out.commands_run, &c);
            }
            let target = file.or(command).unwrap_or_default();
            let mut summary = name.clone();
            if !target.is_empty() {
                summary.push_str(": ");
                summary.push_str(&truncate_for_log(&target, 160));
            }
            if !status.is_empty() {
                summary.push_str(" [");
                summary.push_str(status);
                summary.push(']');
            }
            push_unique(&mut out.tool_actions, &summary);

            if let Some(err) = state.and_then(|s| s.get("error")) {
                let msg = err
                    .as_str()
                    .map(|s| s.to_string())
                    .or_else(|| json_str(err, "message"))
                    .unwrap_or_else(|| truncate_for_log(&err.to_string(), 240));
                push_unique(&mut out.errors, &format!("{name}: {msg}"));
            } else if status == "error" {
                push_unique(&mut out.errors, &format!("{name}: tool reported error"));
            }
        }

        let is_text = event_type.contains("text") || part_type.contains("text");
        let text = part
            .and_then(|p| p.get("text"))
            .and_then(|v| v.as_str())
            .or_else(|| val.get("text").and_then(|v| v.as_str()))
            .map(|s| s.to_string());

        if let Some(t) = text {
            if !t.trim().is_empty() {
                if is_text || last_text.is_none() {
                    if !any_text.is_empty() {
                        any_text.push_str("\n\n");
                    }
                    any_text.push_str(&t);
                }
                last_text = Some(t);
            }
        }
    }

    out.text = if !any_text.trim().is_empty() {
        any_text.trim().to_string()
    } else if let Some(t) = last_text {
        t.trim().to_string()
    } else if saw_json {
        // JSON seen but no text extracted; fall back to cleaned raw for visibility.
        ansi::clean_terminal_noise(raw).trim().to_string()
    } else {
        ansi::clean_terminal_noise(raw).trim().to_string()
    };

    out
}

#[allow(dead_code)]
pub fn parse_ndjson_events(raw: &str) -> (Option<String>, String) {
    let parsed = parse_ndjson_events_detailed(raw);
    (parsed.session_id, parsed.text)
}

fn collect_git_changes(dir: &Path) -> String {
    let mut status_cmd = Command::new("git");
    status_cmd.args(["-C"]).arg(dir).args(["status", "--short"]);
    let status_lines: Vec<String> = match status_cmd.output() {
        Ok(o) if o.status.success() => {
            let raw = String::from_utf8_lossy(&o.stdout);
            raw.lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.trim_end().to_string())
                .collect()
        }
        _ => Vec::new(),
    };

    let mut diff_cmd = Command::new("git");
    diff_cmd.args(["-C"]).arg(dir).args(["diff", "--stat"]);
    let diff_lines: Vec<String> = match diff_cmd.output() {
        Ok(o) if o.status.success() => {
            let raw = String::from_utf8_lossy(&o.stdout);
            raw.lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.trim_end().to_string())
                .collect()
        }
        _ => Vec::new(),
    };

    let mut out = String::new();
    if !status_lines.is_empty() {
        let total = status_lines.len();
        let show: Vec<String> = status_lines.into_iter().take(40).collect();
        out.push_str("status:\n");
        out.push_str(&show.join("\n"));
        if total > 40 {
            out.push_str(&format!("\n... (+{} more files)", total - 40));
        }
    }

    if !diff_lines.is_empty() {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        let total = diff_lines.len();
        let show: Vec<String> = diff_lines.into_iter().take(30).collect();
        out.push_str("diff --stat:\n");
        out.push_str(&show.join("\n"));
        if total > 30 {
            out.push_str(&format!("\n... (+{} more lines)", total - 30));
        }
    }

    out
}

fn is_section_heading(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() {
        return false;
    }
    if t.starts_with('#') {
        return true;
    }
    t.starts_with("**")
        && t.ends_with("**")
        && t.chars().count() <= 120
        && t.chars().count() >= 4
}

pub fn preserve_summary_with_index(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    let total = trimmed.chars().count();
    if total <= max_chars {
        return trimmed.to_string();
    }

    // Keep head ~45% and tail ~50% (leaving room for the marker).
    let head_chars = ((max_chars as f64) * 0.45).round() as usize;
    let tail_chars = ((max_chars as f64) * 0.50).round() as usize;
    let head_chars = head_chars.max(200).min(total);
    let tail_chars = tail_chars.max(200).min(total.saturating_sub(head_chars));

    let head: String = trimmed.chars().take(head_chars).collect();
    let chars: Vec<char> = trimmed.chars().collect();
    let tail_start = chars.len().saturating_sub(tail_chars);
    let tail: String = chars[tail_start..].iter().collect();

    // Collect section headings from the omitted middle for a compact index.
    let middle_start = head_chars.min(chars.len());
    let middle_end = tail_start.min(chars.len());
    let middle: String = if middle_start < middle_end {
        chars[middle_start..middle_end].iter().collect()
    } else {
        String::new()
    };
    let mut sections: Vec<String> = Vec::new();
    for line in middle.lines() {
        if is_section_heading(line) {
            let clean = line.trim().trim_start_matches('#').trim().trim_matches('*').trim();
            if !clean.is_empty() {
                push_unique(&mut sections, &truncate_for_log(clean, 80));
            }
            if sections.len() >= 8 {
                break;
            }
        }
    }
    let omitted = total.saturating_sub(head_chars).saturating_sub(tail_chars);
    let section_index = if sections.is_empty() {
        "none".to_string()
    } else {
        sections.join(" | ")
    };

    format!(
        "{head}\n\n... [{omitted} chars omitted | sections: {section_index} | full log: ecollm raw <id>] ...\n\n{tail}"
    )
}


fn build_readable_cache_log(
    summary: &str,
    raw: &str,
    tool_actions: &[String],
    errors: &[String],
    changed_files: &str,
) -> String {
    let mut out = String::new();
    out.push_str("=== SUMMARY / ASSISTANT OUTPUT ===\n");
    out.push_str(summary.trim());
    out.push_str("\n\n");

    if !tool_actions.is_empty() {
        out.push_str("=== TOOL ACTIONS ===\n");
        for a in tool_actions {
            out.push_str("- ");
            out.push_str(a);
            out.push('\n');
        }
        out.push('\n');
    }

    if !errors.is_empty() {
        out.push_str("=== ERRORS ===\n");
        for e in errors {
            out.push_str("- ");
            out.push_str(e);
            out.push('\n');
        }
        out.push('\n');
    }

    if !changed_files.trim().is_empty() {
        out.push_str("=== GIT STATUS & DIFF STAT ===\n");
        out.push_str(changed_files.trim());
        out.push_str("\n\n");
    }

    out.push_str("=== RAW OUTPUT / NDJSON ===\n");
    out.push_str(raw);
    if !raw.ends_with('\n') {
        out.push('\n');
    }
    out
}

pub fn is_stale_session_error(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let mentions_session = lower.contains("session");
    let stale = lower.contains("not found")
        || lower.contains("does not exist")
        || lower.contains("no such session")
        || lower.contains("unknown session")
        || lower.contains("invalid session")
        || (lower.contains("session id")
            && (lower.contains("invalid") || lower.contains("missing")));
    mentions_session && stale
}

pub fn delegate_task(opts: &DelegateOptions) -> Result<DelegateResult, String> {
    let data_dir = resolve_data_dir();
    let cfg = load_config(&data_dir);

    if !cfg.opencode.enabled {
        return Err("OpenCode overlay is disabled (enable with: ecollm opencode on)".to_string());
    }

    let detected = detect_opencode(&cfg).ok_or_else(|| {
        "OpenCode binary not found. Install OpenCode or set path via: ecollm opencode config --binary <path>".to_string()
    })?;
    let major_version = detected.semver.map(|v| v.0).unwrap_or(2);

    let work_dir = opts
        .dir
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

    let sessions = load_sessions(&data_dir);
    let saved_sid_owned = sessions.get(&normalize_dir_key(&work_dir)).cloned();
    let saved_sid = saved_sid_owned.as_deref();

    let handoff = crate::handoff::load_handoff(&data_dir, &work_dir);
    let rendered_task = crate::handoff::render_prompt_with_handoff(
        &opts.task,
        opts.context.as_deref(),
        &opts.constraints,
        &opts.expected_outputs,
        &handoff,
        cfg.opencode.inject_handoff_context,
    );

    let mut run_opts = opts.clone();
    run_opts.task = rendered_task.clone();

    let mut session_recovered = false;
    let (args, transport) = build_run_args(&run_opts, &cfg, &work_dir, major_version, saved_sid);
    let used_saved_session = opts.session_id.is_none() && !opts.new_session && saved_sid.is_some();

    let start = Instant::now();
    let mut cmd = build_opencode_command(&detected.path, &args);
    cmd.current_dir(&work_dir);
    let output = cmd
        .output()
        .map_err(|e| format!("failed to execute OpenCode: {e}"))?;
    let mut duration_ms = start.elapsed().as_millis() as u64;
    let mut exit_code = output.status.code().unwrap_or(1);

    let stdout_str = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr_str = String::from_utf8_lossy(&output.stderr).into_owned();
    let mut raw = if stderr_str.trim().is_empty() {
        stdout_str
    } else if stdout_str.trim().is_empty() {
        stderr_str
    } else {
        format!("{}\n{}", stdout_str.trim_end(), stderr_str.trim_end())
    };

    let mut parsed = parse_ndjson_events_detailed(&raw);

    // Automatic stale-session recovery: retry once without -s, with full handoff context.
    let stale = used_saved_session
        && exit_code != 0
        && (is_stale_session_error(&raw)
            || parsed.errors.iter().any(|e| is_stale_session_error(e)));
    if stale {
        session_recovered = true;
        let mut retry_opts = run_opts.clone();
        retry_opts.new_session = true;
        retry_opts.session_id = None;
        let (retry_args, _retry_transport) =
            build_run_args(&retry_opts, &cfg, &work_dir, major_version, None);
        let retry_start = Instant::now();
        let mut retry_cmd = build_opencode_command(&detected.path, &retry_args);
        retry_cmd.current_dir(&work_dir);
        if let Ok(retry_out) = retry_cmd.output() {
            duration_ms = start.elapsed().as_millis() as u64 + retry_start.elapsed().as_millis() as u64;
            exit_code = retry_out.status.code().unwrap_or(1);
            let retry_stdout = String::from_utf8_lossy(&retry_out.stdout).into_owned();
            let retry_stderr = String::from_utf8_lossy(&retry_out.stderr).into_owned();
            raw = if retry_stderr.trim().is_empty() {
                retry_stdout
            } else if retry_stdout.trim().is_empty() {
                retry_stderr
            } else {
                format!("{}\n{}", retry_stdout.trim_end(), retry_stderr.trim_end())
            };
            parsed = parse_ndjson_events_detailed(&raw);
            // keep original transport label but mark recovery in result
        } else {
            // keep original failure if retry could not execute
            duration_ms = start.elapsed().as_millis() as u64;
        }
    }

    if let Some(ref sid) = parsed.session_id {
        save_session(&data_dir, &work_dir, sid);
    }

    let summary = preserve_summary_with_index(&parsed.text, cfg.opencode.max_summary_chars);
    let changed_files = collect_git_changes(&work_dir);

    let raw_tokens = tokens::estimate_tokens(&raw);
    let summary_tokens = tokens::estimate_tokens(&summary);
    let saved_tokens = raw_tokens.saturating_sub(summary_tokens);
    let readable_log = build_readable_cache_log(&parsed.text, &raw, &parsed.tool_actions, &parsed.errors, &changed_files);
    let raw_cache_id = cache::save_raw(&data_dir, &readable_log, &cfg).ok();

    let preview: String = format!("opencode: {}", opts.task)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(80)
        .collect();

    let _ = metrics::log_metric(
        &data_dir,
        &MetricEntry {
            timestamp: metrics::now_iso(),
            conversation_id: None,
            category: "opencode".to_string(),
            command_preview: preview,
            raw_bytes: raw.len(),
            compressed_bytes: summary.len(),
            raw_tokens,
            compressed_tokens: summary_tokens,
            saved_tokens,
            exit_code,
            duration_ms,
            cache_id: raw_cache_id.clone(),
        },
    );

    let handoff_entry = crate::handoff::HandoffEntry {
        timestamp: metrics::now_iso(),
        session_id: parsed.session_id.clone(),
        task_summary: truncate_for_log(opts.task.trim(), 180),
        decisions: Vec::new(),
        constraints: opts.constraints.clone(),
        files_touched: parsed.files_touched.clone(),
        commands_run: parsed.commands_run.clone(),
        errors: parsed.errors.clone(),
        outcome_summary: truncate_for_log(&parsed.text, 400),
        ok: exit_code == 0,
        raw_cache_id: raw_cache_id.clone(),
    };
    crate::handoff::record_handoff(
        &data_dir,
        &work_dir,
        handoff_entry,
        cfg.opencode.handoff_max_entries,
        &opts.constraints,
    );

    Ok(DelegateResult {
        ok: exit_code == 0,
        exit_code,
        transport,
        session_id: parsed.session_id,
        duration_ms,
        summary,
        changed_files,
        raw_cache_id,
        raw_tokens,
        summary_tokens,
        tool_actions: parsed.tool_actions,
        files_touched: parsed.files_touched,
        errors: parsed.errors,
        handoff_recorded: true,
        session_recovered,
    })
}

pub fn format_delegate_report(res: &DelegateResult) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "[opencode] status={} exit={} duration={}ms transport={}\n",
        if res.ok { "ok" } else { "error" },
        res.exit_code,
        res.duration_ms,
        res.transport
    ));
    if let Some(ref sid) = res.session_id {
        out.push_str(&format!("session: {sid}\n"));
    }
    if res.session_recovered {
        out.push_str("session_recovered: true (stale session detected; retried with fresh session + handoff context)\n");
    }
    if let Some(ref cid) = res.raw_cache_id {
        out.push_str(&format!(
            "tokens: raw={} -> summary={} | full log: ecollm raw {}\n",
            res.raw_tokens, res.summary_tokens, cid
        ));
    }
    if !res.files_touched.is_empty() {
        out.push_str("\nFiles touched:\n");
        for f in &res.files_touched {
            out.push_str("- ");
            out.push_str(f);
            out.push('\n');
        }
    }
    if !res.errors.is_empty() {
        out.push_str("\nErrors:\n");
        for e in &res.errors {
            out.push_str("- ");
            out.push_str(e);
            out.push('\n');
        }
    }
    if !res.changed_files.is_empty() {
        out.push_str(&format!("\nChanged files:\n{}\n", res.changed_files));
    }
    out.push_str(&format!("\nSummary:\n{}\n", res.summary));
    out
}

fn as_usize(v: &Value, key: &str) -> usize {
    v.get(key).and_then(|x| x.as_u64()).unwrap_or(0) as usize
}
fn as_f64(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(|x| x.as_f64()).unwrap_or(0.0)
}

type TokenBundle = (usize, usize, usize, usize, usize);
const ZERO_TOKENS: TokenBundle = (0, 0, 0, 0, 0);

/// Reads the v2.5.1 nested schema: `{ "input", "output", "reasoning", "cache": { "read", "write" } }`.
fn read_nested_tokens(v: &Value) -> Option<TokenBundle> {
    let tokens = v.get("tokens")?;
    if !tokens.is_object() {
        return None;
    }
    let cache = tokens.get("cache");
    Some((
        as_usize(tokens, "input"),
        as_usize(tokens, "output"),
        as_usize(tokens, "reasoning"),
        cache.map(|c| as_usize(c, "read")).unwrap_or(0),
        cache.map(|c| as_usize(c, "write")).unwrap_or(0),
    ))
}

/// Flat fallback (`inputTokens` / `input_tokens` / `cacheReadTokens` ...).
fn read_flat_tokens(v: &Value) -> TokenBundle {
    (
        as_usize(v, "inputTokens").saturating_add(as_usize(v, "input_tokens")),
        as_usize(v, "outputTokens").saturating_add(as_usize(v, "output_tokens")),
        as_usize(v, "reasoningTokens").saturating_add(as_usize(v, "reasoning_tokens")),
        as_usize(v, "cacheReadTokens")
            .saturating_add(as_usize(v, "cache_read_tokens"))
            .saturating_add(as_usize(v, "cacheRead")),
        as_usize(v, "cacheWriteTokens")
            .saturating_add(as_usize(v, "cache_write_tokens"))
            .saturating_add(as_usize(v, "cacheWrite")),
    )
}

fn read_tokens(v: &Value) -> TokenBundle {
    read_nested_tokens(v).unwrap_or_else(|| read_flat_tokens(v))
}

pub fn parse_opencode_stats_json(raw: &str) -> OpenCodeTodayStats {
    let mut out = OpenCodeTodayStats::default();
    let Ok(val) = serde_json::from_str::<Value>(raw) else {
        return out;
    };

    let totals = val.get("totals").unwrap_or(&val);

    out.sessions = as_usize(totals, "sessions").max(as_usize(&val, "sessions"));
    out.prompts = as_usize(totals, "prompts").max(as_usize(&val, "prompts"));
    out.steps = as_usize(totals, "steps").max(as_usize(&val, "steps"));

    // Top-level v2.5.1 `tokens` object, or flat keys as a fallback.
    let nested = read_nested_tokens(totals).or_else(|| read_nested_tokens(&val));
    let flat = {
        let a = read_flat_tokens(totals);
        if a != ZERO_TOKENS {
            a
        } else {
            read_flat_tokens(&val)
        }
    };
    let (input_tokens, output_tokens, reasoning_tokens, cache_read_tokens, cache_write_tokens) =
        nested.unwrap_or(flat);
    let has_top_tokens = nested.is_some() || flat != ZERO_TOKENS;

    out.input_tokens = input_tokens;
    out.output_tokens = output_tokens;
    out.reasoning_tokens = reasoning_tokens;
    out.cache_read_tokens = cache_read_tokens;
    out.cache_write_tokens = cache_write_tokens;
    out.cost = if totals.get("cost").is_some() {
        as_f64(totals, "cost")
    } else {
        as_f64(&val, "cost")
    };

    if let Some(models) = val.get("models").and_then(|m| m.as_array()) {
        for m in models {
            let model = m.get("model");
            let id = model
                .and_then(|x| x.get("id"))
                .or_else(|| m.get("id"))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let provider_id = model
                .and_then(|x| x.get("providerID").or_else(|| x.get("providerId")))
                .or_else(|| m.get("providerID").or_else(|| m.get("providerId")))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let (mi, mo, mr, mcr, _mcw) = read_tokens(m);
            let usage = OpenCodeModelUsage {
                id,
                provider_id,
                steps: as_usize(m, "steps"),
                input_tokens: mi,
                output_tokens: mo,
                reasoning_tokens: mr,
                cache_read_tokens: mcr,
                cost: as_f64(m, "cost"),
            };
            // If the report has no top-level token totals, accumulate from models.
            if !has_top_tokens {
                out.input_tokens = out.input_tokens.saturating_add(usage.input_tokens);
                out.output_tokens = out.output_tokens.saturating_add(usage.output_tokens);
                out.reasoning_tokens = out.reasoning_tokens.saturating_add(usage.reasoning_tokens);
                out.cache_read_tokens = out.cache_read_tokens.saturating_add(usage.cache_read_tokens);
                out.cost += usage.cost;
            }
            out.models.push(usage);
        }
        if out.steps == 0 {
            out.steps = out.models.iter().map(|m| m.steps).sum();
        }
    }

    out.total_active_tokens = out
        .input_tokens
        .saturating_add(out.output_tokens)
        .saturating_add(out.reasoning_tokens);
    out.available = true;
    out
}

pub fn fetch_today_stats(cfg: &Config) -> OpenCodeTodayStats {
    let Some(detected) = detect_opencode(cfg) else {
        return OpenCodeTodayStats::default();
    };
    let args = vec![
        "stats".to_string(),
        "--days".to_string(),
        "0".to_string(),
        "--cost".to_string(),
        "--models".to_string(),
        "--json".to_string(),
    ];
    let output = build_opencode_command(&detected.path, &args).output();
    let Ok(out) = output else {
        return OpenCodeTodayStats::default();
    };
    if !out.status.success() {
        return OpenCodeTodayStats::default();
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return OpenCodeTodayStats::default();
    }
    parse_opencode_stats_json(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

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
            loaded.get(&normalize_dir_key(Path::new("."))).map(String::as_str),
            Some("ses_xyz")
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parses_opencode_stats_json() {
        // Actual `opencode stats --days 0 --cost --models --json` (v2.5.1) shape.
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
        assert!(parsed.tool_actions.iter().any(|a| a.contains("read") && a.contains("src/main.rs")));
        assert!(parsed.tool_actions.iter().any(|a| a.contains("bash") && a.contains("cargo test")));
        assert!(parsed.errors.iter().any(|e| e.contains("oldString not found")));
        assert!(parsed.errors.iter().any(|e| e.contains("rate limit warning")));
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
        // section index should mention the middle section heading
        assert!(out.contains("Middle Section") || out.contains("Final Notes"));
        // shorter than original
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
        assert!(is_stale_session_error("Session ID is invalid or does not exist"));
        assert!(is_stale_session_error("unknown session: ses_123"));
        assert!(is_stale_session_error("No such session"));
        assert!(!is_stale_session_error("compilation error: missing semicolon"));
        assert!(!is_stale_session_error("not found: file.rs"));
        assert!(!is_stale_session_error(""));
    }
}
