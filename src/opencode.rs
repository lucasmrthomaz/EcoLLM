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
            .and_then(|e| {
                e.get("data")
                    .and_then(|d| d.get("message"))
                    .or_else(|| e.get("message"))
            })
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
    let saved_sid = sessions.get(&normalize_dir_key(&work_dir)).map(String::as_str);

    let (args, transport) =
        build_run_args(opts, &cfg, &work_dir, major_version, saved_sid);

    let start = Instant::now();
    let mut cmd = build_opencode_command(&detected.path, &args);
    cmd.current_dir(&work_dir);
    let output = cmd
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
}
