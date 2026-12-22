use crate::cache;
use crate::config::{load_config, resolve_data_dir, Config};
use crate::metrics::{self, MetricEntry};
use crate::opencode::parser::{
    build_readable_cache_log, collect_git_changes, is_stale_session_error,
    parse_ndjson_events_detailed, preserve_summary_with_index, truncate_for_log,
};
use crate::opencode::router::build_run_args;
use crate::opencode::{
    load_sessions, normalize_dir_key, save_session, DelegateOptions, DelegateResult,
    DetectedOpenCode, OpenCodeStatus,
};
use crate::tokens;
use std::collections::HashSet;
use std::env;
use std::fs;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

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
        if let Ok(up) = env::var("USERPROFILE") {
            let u = PathBuf::from(&up);
            raw_candidates.push(u.join("scoop").join("shims").join("opencode.exe"));
            raw_candidates.push(
                u.join("scoop")
                    .join("apps")
                    .join("opencode")
                    .join("current")
                    .join("opencode.exe"),
            );
            raw_candidates.push(u.join(".opencode").join("bin").join("opencode.exe"));
            raw_candidates.push(
                u.join("AppData")
                    .join("Roaming")
                    .join("npm")
                    .join("opencode.cmd"),
            );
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
                for name in [
                    "opencode.exe",
                    "opencode.cmd",
                    "opencode.ps1",
                    "opencode.bat",
                ] {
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
    let env_override = env::var("ECOLLM_OPENCODE_BIN").ok();
    detect_opencode_with_override(cfg, env_override.as_deref())
}

pub fn detect_opencode_with_override(
    cfg: &Config,
    bin_override: Option<&str>,
) -> Option<DetectedOpenCode> {
    if let Some(raw_override) = bin_override {
        let trimmed = raw_override.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("none")
            || trimmed.eq_ignore_ascii_case("missing")
        {
            return None;
        }
        let p = PathBuf::from(trimmed);
        if !p.is_file() {
            return None;
        }
        let version = probe_version(&p);
        let semver = version.as_deref().and_then(parse_semver);
        return Some(DetectedOpenCode {
            path: p,
            version,
            semver,
        });
    }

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

    detected.sort_by(|a, b| {
        b.semver
            .unwrap_or((0, 0, 0))
            .cmp(&a.semver.unwrap_or((0, 0, 0)))
            .then_with(|| ext_priority(&b.path).cmp(&ext_priority(&a.path)))
    });

    detected.into_iter().next()
}

pub fn has_opencode_binary(cfg: &Config) -> bool {
    let env_override = env::var("ECOLLM_OPENCODE_BIN").ok();
    has_opencode_binary_with_override(cfg, env_override.as_deref())
}

pub fn has_opencode_binary_with_override(cfg: &Config, bin_override: Option<&str>) -> bool {
    if let Some(raw_override) = bin_override {
        let trimmed = raw_override.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("none")
            || trimmed.eq_ignore_ascii_case("missing")
        {
            return false;
        }
        return Path::new(trimmed).is_file();
    }
    if let Some(ref custom) = cfg.opencode.binary_path {
        if Path::new(custom.trim()).is_file() {
            return true;
        }
    }
    !collect_candidate_binaries().is_empty()
}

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
            duration_ms =
                start.elapsed().as_millis() as u64 + retry_start.elapsed().as_millis() as u64;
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
        } else {
            duration_ms = start.elapsed().as_millis() as u64;
        }
    }

    // Circuit-breaker & fallback model chain on 429 / quota errors
    let mut active_model = crate::opencode::router::resolve_model_for_complexity(&run_opts, &cfg)
        .map(|s| s.to_string());
    if exit_code != 0 {
        if let Some((mut retry_ms, mut reason, mut status_code)) =
            crate::opencode::quota_guard::detect_quota_error(&raw, &parsed.errors)
        {
            let mut recovered_via_fallback = false;
            for fb_model in &cfg.opencode.fallback_models {
                let fb = fb_model.trim();
                if fb.is_empty() || active_model.as_deref() == Some(fb) {
                    continue;
                }
                let mut fb_opts = run_opts.clone();
                fb_opts.model = Some(fb.to_string());
                let (fb_args, _) = build_run_args(
                    &fb_opts,
                    &cfg,
                    &work_dir,
                    major_version,
                    if session_recovered { None } else { saved_sid },
                );
                let fb_start = Instant::now();
                let mut fb_cmd = build_opencode_command(&detected.path, &fb_args);
                fb_cmd.current_dir(&work_dir);
                if let Ok(fb_out) = fb_cmd.output() {
                    duration_ms += fb_start.elapsed().as_millis() as u64;
                    exit_code = fb_out.status.code().unwrap_or(1);
                    let fb_stdout = String::from_utf8_lossy(&fb_out.stdout).into_owned();
                    let fb_stderr = String::from_utf8_lossy(&fb_out.stderr).into_owned();
                    raw = if fb_stderr.trim().is_empty() {
                        fb_stdout
                    } else if fb_stdout.trim().is_empty() {
                        fb_stderr
                    } else {
                        format!("{}\n{}", fb_stdout.trim_end(), fb_stderr.trim_end())
                    };
                    parsed = parse_ndjson_events_detailed(&raw);
                    active_model = Some(fb.to_string());
                    if exit_code == 0 {
                        recovered_via_fallback = true;
                        break;
                    }
                    if let Some((r_ms, r_msg, r_code)) =
                        crate::opencode::quota_guard::detect_quota_error(&raw, &parsed.errors)
                    {
                        retry_ms = r_ms;
                        reason = r_msg;
                        status_code = r_code;
                    } else {
                        break;
                    }
                }
            }
            if !recovered_via_fallback {
                let _ = crate::opencode::quota_guard::record_cooldown(
                    &data_dir,
                    retry_ms,
                    &reason,
                    active_model.clone(),
                    status_code,
                );
            }
        }
    } else {
        let _ = crate::opencode::quota_guard::clear_cooldown(&data_dir);
    }

    if let Some(ref sid) = parsed.session_id {
        save_session(&data_dir, &work_dir, sid);
    }

    let summary = preserve_summary_with_index(&parsed.text, cfg.opencode.max_summary_chars);
    let changed_files = collect_git_changes(&work_dir);

    let raw_tokens = tokens::estimate_tokens(&raw);
    let summary_tokens = tokens::estimate_tokens(&summary);
    let saved_tokens = raw_tokens.saturating_sub(summary_tokens);
    let readable_log = build_readable_cache_log(
        &parsed.text,
        &raw,
        &parsed.tool_actions,
        &parsed.errors,
        &changed_files,
    );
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_ID: AtomicU64 = AtomicU64::new(1);

    #[test]
    fn opencode_bin_override_blocks_system_fallback_and_uses_explicit_file() {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let tmp = env::temp_dir().join(format!("ecollm_oc_client_test_{}_{}", std::process::id(), id));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let cfg = Config::default();

        // Explicit missing/none/empty overrides must return None / false without falling back
        assert!(detect_opencode_with_override(&cfg, Some("")).is_none());
        assert!(detect_opencode_with_override(&cfg, Some("none")).is_none());
        assert!(detect_opencode_with_override(&cfg, Some("missing")).is_none());
        assert!(detect_opencode_with_override(
            &cfg,
            Some(tmp.join("does_not_exist").to_string_lossy().as_ref())
        )
        .is_none());
        assert!(!has_opencode_binary_with_override(&cfg, Some("none")));
        assert!(!has_opencode_binary_with_override(&cfg, Some("missing")));
        assert!(!has_opencode_binary_with_override(&cfg, Some("")));

        // Explicit existing script must be detected directly
        #[cfg(windows)]
        let script = {
            let p = tmp.join("mock_opencode.cmd");
            fs::write(&p, "@echo off\r\necho opencode v2.5.9\r\n").unwrap();
            p
        };
        #[cfg(not(windows))]
        let script = {
            use std::os::unix::fs::PermissionsExt;
            let p = tmp.join("mock_opencode.sh");
            fs::write(&p, "#!/bin/sh\necho 'opencode v2.5.9'\n").unwrap();
            let mut perms = fs::metadata(&p).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&p, perms).unwrap();
            p
        };

        let s = script.to_string_lossy().to_string();
        assert!(has_opencode_binary_with_override(&cfg, Some(&s)));
        let det = detect_opencode_with_override(&cfg, Some(&s)).expect("detected custom script");
        assert_eq!(det.path, script);
        assert_eq!(det.version.as_deref(), Some("opencode v2.5.9"));
        assert_eq!(det.semver, Some((2, 5, 9)));

        let _ = fs::remove_dir_all(&tmp);
    }
}
