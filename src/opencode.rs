use crate::cache;
use crate::config::{load_config, resolve_data_dir, Config};
use crate::filters::ansi;
use crate::metrics::{self, MetricEntry};
use crate::tokens;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenCodeStatus {
    pub installed: bool,
    pub enabled: bool,
    pub binary_path: Option<String>,
    pub version: Option<String>,
    pub server_url: String,
    pub server_reachable: bool,
    pub model: Option<String>,
    pub agent: Option<String>,
    pub auto_approve: bool,
    pub continue_session: bool,
    pub workspace_session: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DelegateOptions {
    pub task: String,
    pub dir: Option<String>,
    pub model: Option<String>,
    pub session_id: Option<String>,
    pub continue_session: Option<bool>,
    pub new_session: bool,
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

pub fn detect_opencode_binary(cfg: &Config) -> Option<PathBuf> {
    if let Some(ref custom) = cfg.opencode.binary_path {
        let p = PathBuf::from(custom.trim());
        if p.is_file() {
            return Some(p);
        }
    }

    if let Ok(path_var) = env::var("PATH") {
        let names: &[&str] = if cfg!(windows) {
            &["opencode.exe", "opencode.cmd", "opencode.ps1", "opencode.bat"]
        } else {
            &["opencode"]
        };
        for dir in env::split_paths(&path_var) {
            for name in names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    #[cfg(windows)]
    {
        let mut candidates = Vec::new();
        if let Ok(up) = env::var("USERPROFILE") {
            let u = PathBuf::from(up);
            candidates.push(u.join("scoop").join("apps").join("nodejs").join("current").join("bin").join("opencode.ps1"));
            candidates.push(u.join("scoop").join("shims").join("opencode.exe"));
            candidates.push(u.join(".opencode").join("bin").join("opencode.exe"));
            candidates.push(u.join("AppData").join("Roaming").join("npm").join("opencode.cmd"));
        }
        if let Ok(local) = env::var("LOCALAPPDATA") {
            candidates.push(PathBuf::from(local).join("opencode").join("opencode.exe"));
        }
        for c in candidates {
            if c.is_file() {
                return Some(c);
            }
        }
    }

    #[cfg(not(windows))]
    {
        if let Ok(home) = env::var("HOME") {
            let h = PathBuf::from(home);
            for c in [
                h.join(".opencode").join("bin").join("opencode"),
                h.join(".local").join("bin").join("opencode"),
                PathBuf::from("/usr/local/bin/opencode"),
            ] {
                if c.is_file() {
                    return Some(c);
                }
            }
        }
    }

    None
}

pub fn probe_version(bin: &Path) -> Option<String> {
    let args = vec!["--version".to_string()];
    let out = build_opencode_command(bin, &args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .map(|s| s.to_string());
    first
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

pub fn get_status(workspace_dir: Option<&Path>) -> OpenCodeStatus {
    let data_dir = resolve_data_dir();
    let cfg = load_config(&data_dir);
    let bin = detect_opencode_binary(&cfg);
    let version = bin.as_deref().and_then(probe_version);
    let server_reachable = is_server_reachable(&cfg.opencode.server_url);

    let workspace_session = workspace_dir.and_then(|d| {
        let sessions = load_sessions(&data_dir);
        sessions.get(&normalize_dir_key(d)).cloned()
    });

    OpenCodeStatus {
        installed: bin.is_some(),
        enabled: cfg.opencode.enabled,
        binary_path: bin.map(|p| p.to_string_lossy().to_string()),
        version,
        server_url: cfg.opencode.server_url,
        server_reachable,
        model: cfg.opencode.model,
        agent: cfg.opencode.agent,
        auto_approve: cfg.opencode.auto_approve,
        continue_session: cfg.opencode.continue_session,
        workspace_session,
    }
}

pub fn parse_ndjson_events(raw: &str) -> (Option<String>, String) {
    let mut session_id: Option<String> = None;
    let mut text_parts: Vec<String> = Vec::new();
    let mut saw_json = false;

    for line in raw.lines() {
        let t = line.trim();
        if !t.starts_with('{') {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(t) else {
            continue;
        };
        saw_json = true;

        if session_id.is_none() {
            session_id = val
                .get("sessionID")
                .or_else(|| val.get("sessionId"))
                .or_else(|| val.get("session_id"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
        }

        // OpenCode JSON event formats:
        // {"type":"text","part":{"text":"..."}} or {"type":"message","text":"..."} or {"content":"..."}
        if let Some(part_text) = val
            .get("part")
            .and_then(|p| p.get("text"))
            .and_then(|v| v.as_str())
        {
            if !part_text.trim().is_empty() {
                text_parts.push(part_text.to_string());
            }
        } else if let Some(msg_text) = val.get("text").and_then(|v| v.as_str()) {
            if !msg_text.trim().is_empty() {
                text_parts.push(msg_text.to_string());
            }
        } else if let Some(err_msg) = val
            .get("error")
            .and_then(|e| e.get("data").and_then(|d| d.get("message")).or_else(|| e.get("message")))
            .and_then(|v| v.as_str())
        {
            text_parts.push(format!("ERROR: {err_msg}"));
        }
    }

    if saw_json && !text_parts.is_empty() {
        (session_id, text_parts.join("\n"))
    } else {
        (session_id, ansi::clean_terminal_noise(raw))
    }
}

fn collect_git_changes(dir: &Path) -> String {
    let status = Command::new("git")
        .args(["-C", &dir.to_string_lossy(), "status", "--short"])
        .output();
    let Ok(st) = status else {
        return String::new();
    };
    if !st.status.success() {
        return String::new();
    }
    let st_text = String::from_utf8_lossy(&st.stdout).trim().to_string();
    if st_text.is_empty() {
        return "clean (no working tree changes)".to_string();
    }
    let lines: Vec<&str> = st_text.lines().take(25).collect();
    let mut out = lines.join("\n");
    let total = st_text.lines().count();
    if total > 25 {
        out.push_str(&format!("\n... (+{} more files)", total - 25));
    }
    out
}

fn truncate_summary(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let tail_budget = max_chars.saturating_sub(60);
    let chars: Vec<char> = trimmed.chars().collect();
    let tail: String = chars[chars.len().saturating_sub(tail_budget)..]
        .iter()
        .collect();
    format!("... [truncated; use ecollm raw <id> for full log] ...\n{tail}")
}

pub fn delegate_task(opts: &DelegateOptions) -> Result<DelegateResult, String> {
    let data_dir = resolve_data_dir();
    let cfg = load_config(&data_dir);

    if !cfg.opencode.enabled {
        return Err("OpenCode overlay is disabled (enable with: ecollm opencode on)".to_string());
    }

    let bin = detect_opencode_binary(&cfg).ok_or_else(|| {
        "OpenCode binary not found. Install OpenCode or set path via: ecollm opencode config --binary <path>".to_string()
    })?;

    let work_dir = opts
        .dir
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

    let server_up = is_server_reachable(&cfg.opencode.server_url);
    let transport = if server_up {
        format!("http-attach ({})", cfg.opencode.server_url)
    } else {
        "cli-headless (opencode run)".to_string()
    };

    let mut args = vec!["run".to_string(), "--format".to_string(), "json".to_string()];
    if server_up {
        args.push("--attach".to_string());
        args.push(cfg.opencode.server_url.clone());
    }
    args.push("--dir".to_string());
    args.push(work_dir.to_string_lossy().to_string());

    if cfg.opencode.auto_approve {
        args.push("--auto".to_string());
    }

    if let Some(model) = opts.model.as_deref().or(cfg.opencode.model.as_deref()) {
        if !model.trim().is_empty() {
            args.push("-m".to_string());
            args.push(model.trim().to_string());
        }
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
            let sessions = load_sessions(&data_dir);
            if let Some(saved_sid) = sessions.get(&normalize_dir_key(&work_dir)) {
                args.push("-s".to_string());
                args.push(saved_sid.clone());
            }
        }
    }

    args.push(opts.task.clone());

    let start = Instant::now();
    let output = build_opencode_command(&bin, &args)
        .output()
        .map_err(|e| format!("failed to execute OpenCode: {e}"))?;
    let duration_ms = start.elapsed().as_millis() as u64;
    let exit_code = output.status.code().unwrap_or(1);

    let stdout_str = String::from_utf8_lossy(&output.stdout);
    let stderr_str = String::from_utf8_lossy(&output.stderr);
    let raw = if stderr_str.trim().is_empty() {
        stdout_str.into_owned()
    } else if stdout_str.trim().is_empty() {
        stderr_str.into_owned()
    } else {
        format!("{}\n{}", stdout_str.trim_end(), stderr_str.trim_end())
    };

    let (parsed_sid, extracted_text) = parse_ndjson_events(&raw);
    if let Some(ref sid) = parsed_sid {
        save_session(&data_dir, &work_dir, sid);
    }

    let summary = truncate_summary(&extracted_text, cfg.opencode.max_summary_chars);
    let changed_files = collect_git_changes(&work_dir);

    let raw_tokens = tokens::estimate_tokens(&raw);
    let summary_tokens = tokens::estimate_tokens(&summary);
    let saved_tokens = raw_tokens.saturating_sub(summary_tokens);
    let raw_cache_id = cache::save_raw(&data_dir, &raw, &cfg).ok();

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

    Ok(DelegateResult {
        ok: exit_code == 0,
        exit_code,
        transport,
        session_id: parsed_sid,
        duration_ms,
        summary,
        changed_files,
        raw_cache_id,
        raw_tokens,
        summary_tokens,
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
    if let Some(ref cid) = res.raw_cache_id {
        out.push_str(&format!(
            "tokens: raw={} -> summary={} | full log: ecollm raw {}\n",
            res.raw_tokens, res.summary_tokens, cid
        ));
    }
    if !res.changed_files.is_empty() {
        out.push_str(&format!("\nChanged files:\n{}\n", res.changed_files));
    }
    out.push_str(&format!("\nSummary:\n{}\n", res.summary));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_server_host_and_port() {
        assert_eq!(
            parse_host_port("http://127.0.0.1:4096"),
            Some(("127.0.0.1".to_string(), 4096))
        );
        assert_eq!(
            parse_host_port("http://localhost:5000/api"),
            Some(("localhost".to_string(), 5000))
        );
        assert_eq!(parse_host_port("invalid"), None);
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
        assert_eq!(loaded.get(&normalize_dir_key(Path::new("."))).map(String::as_str), Some("ses_xyz"));
        let _ = fs::remove_dir_all(&tmp);
    }
}
