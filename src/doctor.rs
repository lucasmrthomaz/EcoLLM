use crate::cache;
use crate::config::{config_path, load_config, resolve_data_dir, Config};
use crate::hooks;
use crate::metrics;
use crate::metrics::transcript::antigravity_brain_dir;
use crate::opencode;
use chrono::Utc;
use serde::Serialize;
use serde_json::Value;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum DoctorCheckStatus {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorCheck {
    pub name: String,
    pub status: DoctorCheckStatus,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorE2eReport {
    pub ok: bool,
    pub exit_code: i32,
    pub read_only: bool,
    pub checks: Vec<DoctorCheck>,
    pub summary: String,
}

#[derive(Debug, Clone)]
pub struct DoctorContext {
    pub data_dir: PathBuf,
    pub brain_dir: Option<PathBuf>,
    pub plugin_dir: Option<PathBuf>,
    pub ide_extensions_dir: Option<PathBuf>,
    pub opencode_bin_override: Option<String>,
}

impl DoctorContext {
    pub fn from_env() -> Self {
        Self {
            data_dir: resolve_data_dir(),
            brain_dir: antigravity_brain_dir(),
            plugin_dir: resolve_global_plugin_dir(),
            ide_extensions_dir: resolve_ide_extensions_dir(),
            opencode_bin_override: env::var("ECOLLM_OPENCODE_BIN").ok(),
        }
    }
}

pub fn run_doctor() -> i32 {
    let data_dir = resolve_data_dir();
    let cfg = load_config(&data_dir);

    println!("EcoLLM Doctor");
    println!("=============");
    println!("Data dir      : {}", data_dir.display());
    println!("Profile       : {}", cfg.profile);
    println!("Context budget: {} tokens", cfg.context_budget_tokens);
    println!(
        "Notice step   : {} tokens",
        cfg.savings_notice_step_tokens
    );
    println!(
        "Cache limits  : {} files / {} MB",
        cfg.max_cache_files,
        cfg.max_cache_bytes / (1024 * 1024)
    );

    if let Ok(recent) = cache::list_recent(&data_dir, 5) {
        println!("Cached outputs: {} recent entries", recent.len());
    }

    let oc_status = opencode::get_status(None);
    println!(
        "OpenCode      : installed={} (version={}, path={}), overlay_enabled={}, service_running={}",
        oc_status.installed,
        oc_status.version.as_deref().unwrap_or("n/a"),
        oc_status.binary_path.as_deref().unwrap_or("none"),
        oc_status.enabled,
        oc_status.service_running
    );

    // Check global plugin installation dynamically without hardcoded user paths
    if let Some(plugin_dir) = resolve_global_plugin_dir() {
        let manifest_ok = plugin_dir.join("plugin.json").exists();
        let hooks_ok = plugin_dir.join("hooks.json").exists();
        let mcp_ok = plugin_dir.join("mcp_config.json").exists();
        let rules_ok = plugin_dir.join("rules").join("AGENTS.md").exists();
        let skill_ok = plugin_dir.join("skills").join("ecollm").join("SKILL.md").exists();
        let auto_capture_ok = plugin_dir
            .join("skills")
            .join("auto-capture")
            .join("SKILL.md")
            .exists();
        let ide_vsix_ok = plugin_dir
            .join("ide")
            .join("ecollm-statusbar.vsix")
            .exists();
        println!(
            "Plugin bundle : {} (manifest={}, hooks={}, mcp={}, rules={}, skill={}, auto_capture={}, ide_vsix={})",
            plugin_dir.display(),
            manifest_ok,
            hooks_ok,
            mcp_ok,
            rules_ok,
            skill_ok,
            auto_capture_ok,
            ide_vsix_ok
        );
    }

    // In-process hook serialization self-check
    let sample_hook = r#"{"conversationId":"doctor","toolCall":{"name":"run_command","args":{"CommandLine":"git status"}}}"#;
    let exe = env::current_exe().unwrap_or_else(|_| Path::new("ecollm").to_path_buf());
    let out = hooks::handle_pre_tool_payload(sample_hook, &Config::default(), &exe, &data_dir);
    let hook_ok = out.decision == "allow" && out.overwrite.is_some();
    println!("Hook self-test: {}", if hook_ok { "PASS" } else { "FAIL" });

    if hook_ok { 0 } else { 1 }
}

pub fn run_doctor_e2e(json: bool) -> i32 {
    let ctx = DoctorContext::from_env();
    let report = run_doctor_e2e_with_context(&ctx);
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_string())
        );
    } else {
        println!("EcoLLM Doctor --e2e (read-only)");
        println!("===============================");
        println!("Data dir : {}", ctx.data_dir.display());
        println!(
            "Brain dir: {}",
            ctx.brain_dir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "unset".to_string())
        );
        for check in &report.checks {
            let tag = match check.status {
                DoctorCheckStatus::Pass => "PASS",
                DoctorCheckStatus::Warn => "WARN",
                DoctorCheckStatus::Fail => "FAIL",
            };
            println!("[{tag}] {}: {}", check.name, check.message);
        }
        println!("Summary  : {}", report.summary);
    }
    report.exit_code
}

fn validate_json_file<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let parsed = serde_json::from_str::<T>(&raw)
        .map_err(|e| format!("invalid JSON in {}: {e}", path.display()))?;
    Ok(Some(parsed))
}

fn check_config_data_dir(ctx: &DoctorContext) -> (DoctorCheck, Config) {
    let mut errors = Vec::new();
    let mut present_files = Vec::new();

    if ctx.data_dir.exists() {
        if !ctx.data_dir.is_dir() {
            errors.push(format!(
                "data_dir {} is not a directory",
                ctx.data_dir.display()
            ));
        } else if let Err(e) = fs::read_dir(&ctx.data_dir) {
            errors.push(format!(
                "data_dir {} is not readable: {e}",
                ctx.data_dir.display()
            ));
        }
    }

    let cfg = match validate_json_file::<Config>(&config_path(&ctx.data_dir)) {
        Ok(Some(c)) => {
            present_files.push("config.json");
            c
        }
        Ok(None) => Config::default(),
        Err(e) => {
            errors.push(e);
            Config::default()
        }
    };

    match validate_json_file::<opencode::CooldownState>(&opencode::cooldown_path(&ctx.data_dir)) {
        Ok(Some(_)) => present_files.push("opencode_cooldown.json"),
        Ok(None) => {}
        Err(e) => errors.push(e),
    }

    match validate_json_file::<metrics::QuotaWindows>(&metrics::quota_windows_path(&ctx.data_dir)) {
        Ok(Some(_)) => present_files.push("quota_windows.json"),
        Ok(None) => {}
        Err(e) => errors.push(e),
    }

    if errors.is_empty() {
        let mode = metrics::resolve_agy_mode(cfg.daily_quota_tokens, cfg.agy_quota_calibrated);
        let msg = if present_files.is_empty() {
            format!(
                "data_dir ready ({}; using defaults, agy_mode={mode})",
                ctx.data_dir.display()
            )
        } else {
            format!(
                "valid JSON for {} (agy_mode={mode}, daily_quota_tokens={})",
                present_files.join(", "),
                cfg.daily_quota_tokens
            )
        };
        (
            DoctorCheck {
                name: "config_data_dir".to_string(),
                status: DoctorCheckStatus::Pass,
                message: msg,
                details: Some(serde_json::json!({
                    "data_dir": ctx.data_dir.display().to_string(),
                    "present_files": present_files,
                    "agy_mode": mode,
                    "daily_quota_tokens": cfg.daily_quota_tokens,
                    "agy_quota_calibrated": cfg.agy_quota_calibrated,
                })),
            },
            cfg,
        )
    } else {
        (
            DoctorCheck {
                name: "config_data_dir".to_string(),
                status: DoctorCheckStatus::Fail,
                message: errors.join("; "),
                details: Some(serde_json::json!({
                    "data_dir": ctx.data_dir.display().to_string(),
                    "errors": errors,
                })),
            },
            cfg,
        )
    }
}

fn check_agy_transcripts(ctx: &DoctorContext, cfg: &Config) -> DoctorCheck {
    let Some(ref brain_dir) = ctx.brain_dir else {
        return DoctorCheck {
            name: "agy_transcripts".to_string(),
            status: DoctorCheckStatus::Fail,
            message: "Antigravity brain directory could not be resolved".to_string(),
            details: None,
        };
    };

    if !brain_dir.is_dir() {
        return DoctorCheck {
            name: "agy_transcripts".to_string(),
            status: DoctorCheckStatus::Fail,
            message: format!("brain_dir does not exist: {}", brain_dir.display()),
            details: None,
        };
    }

    if let Err(e) = fs::read_dir(brain_dir) {
        return DoctorCheck {
            name: "agy_transcripts".to_string(),
            status: DoctorCheckStatus::Fail,
            message: format!("brain_dir is not readable ({}): {e}", brain_dir.display()),
            details: None,
        };
    }

    let now = Utc::now();
    let pinned_start =
        metrics::get_pinned_agy_window_start(&ctx.data_dir, cfg.agy_window_hours, now);
    let summary = metrics::scan_brain_dir_window_since_with_options(
        brain_dir,
        &ctx.data_dir,
        cfg.agy_window_hours,
        pinned_start,
        now,
        true,
    );
    let agy_mode = metrics::resolve_agy_mode(cfg.daily_quota_tokens, cfg.agy_quota_calibrated);
    let status = if summary.skipped_corrupted_lines > 0 {
        DoctorCheckStatus::Warn
    } else {
        DoctorCheckStatus::Pass
    };
    let mut msg = format!(
        "convs={} (today={}), steps={}, window_tokens={}, exact_telemetry={}, agy_mode={}",
        summary.window_conversations,
        summary.today_conversations,
        summary.window_steps,
        summary.window_active_tokens,
        summary.exact_telemetry,
        agy_mode
    );
    if summary.skipped_corrupted_lines > 0 {
        msg.push_str(&format!(
            ", skipped_corrupted_lines={}",
            summary.skipped_corrupted_lines
        ));
    }
    DoctorCheck {
        name: "agy_transcripts".to_string(),
        status,
        message: msg,
        details: Some(serde_json::json!({
            "brain_dir": brain_dir.display().to_string(),
            "window_conversations": summary.window_conversations,
            "today_conversations": summary.today_conversations,
            "window_steps": summary.window_steps,
            "window_active_tokens": summary.window_active_tokens,
            "today_active_tokens": summary.today_active_tokens,
            "exact_telemetry": summary.exact_telemetry,
            "skipped_corrupted_lines": summary.skipped_corrupted_lines,
            "agy_mode": agy_mode,
        })),
    }
}

fn check_opencode_stats_and_health(
    ctx: &DoctorContext,
    cfg: &Config,
) -> (
    DoctorCheck,
    bool,
    Option<String>,
    opencode::OpenCodeTodayStats,
    Option<String>,
) {
    let detected =
        opencode::client::detect_opencode_with_override(cfg, ctx.opencode_bin_override.as_deref());
    let (installed, version, bin_path) = match &detected {
        Some(d) => (
            true,
            d.version.clone(),
            Some(d.path.to_string_lossy().to_string()),
        ),
        None => (false, None, None),
    };

    let health = opencode::get_health_snapshot(&ctx.data_dir, cfg.opencode.enabled, installed);
    let (stats, stats_warn) = if installed {
        opencode::stats::fetch_today_stats_detailed_with_override(
            cfg,
            ctx.opencode_bin_override.as_deref(),
        )
    } else {
        (
            opencode::OpenCodeTodayStats::default(),
            if cfg.opencode.enabled {
                Some("OpenCode binary not found".to_string())
            } else {
                None
            },
        )
    };

    let warn_is_429 = stats_warn.as_deref().is_some_and(|w| {
        let lower = w.to_ascii_lowercase();
        lower.contains("429")
            || lower.contains("rate limit")
            || lower.contains("free usage limit")
    });

    let (status, message) = if health.in_cooldown {
        let rem = health
            .cooldown_remaining_label
            .as_deref()
            .unwrap_or("active");
        let reason = health
            .cooldown_reason
            .as_deref()
            .unwrap_or("429 rate limit");
        (
            DoctorCheckStatus::Warn,
            format!(
                "OpenCode active 429 cooldown ({rem}): {reason} (stats_available={})",
                stats.available
            ),
        )
    } else if !cfg.opencode.enabled {
        (
            DoctorCheckStatus::Warn,
            "OpenCode overlay disabled in config.json".to_string(),
        )
    } else if !installed {
        (
            DoctorCheckStatus::Fail,
            "OpenCode enabled in config.json, but binary not found".to_string(),
        )
    } else if !stats.available {
        if warn_is_429 {
            (
                DoctorCheckStatus::Warn,
                stats_warn
                    .clone()
                    .unwrap_or_else(|| "OpenCode rate limited (429)".to_string()),
            )
        } else {
            (
                DoctorCheckStatus::Fail,
                stats_warn
                    .clone()
                    .unwrap_or_else(|| "opencode stats --json returned invalid output".to_string()),
            )
        }
    } else {
        (
            DoctorCheckStatus::Pass,
            format!(
                "version={}, sessions={}, active_tokens={}, models={}, cost=${:.4}",
                version.as_deref().unwrap_or("unknown"),
                stats.sessions,
                stats.total_active_tokens,
                stats.models.len(),
                stats.cost
            ),
        )
    };

    let check = DoctorCheck {
        name: "opencode_stats_and_health".to_string(),
        status,
        message,
        details: Some(serde_json::json!({
            "installed": installed,
            "enabled": cfg.opencode.enabled,
            "version": version,
            "binary_path": bin_path,
            "health": health,
            "stats_available": stats.available,
            "stats_tokens": stats.total_active_tokens,
            "stats_warning": stats_warn,
        })),
    };

    (check, installed, version, stats, stats_warn)
}

fn find_installed_ide_extension(dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name.starts_with("ecollm.ecollm-statusbar") && entry.path().is_dir() {
            return Some(entry.path());
        }
    }
    None
}

fn check_plugin_and_vsix(ctx: &DoctorContext) -> DoctorCheck {
    let mut missing = Vec::new();
    let exe_name = if cfg!(windows) {
        "ecollm.exe"
    } else {
        "ecollm"
    };

    let plugin_dir_str = ctx
        .plugin_dir
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "unresolved".to_string());

    let mut vsix_size: u64 = 0;
    if let Some(ref pdir) = ctx.plugin_dir {
        let bin_path = pdir.join("bin").join(exe_name);
        if !bin_path.is_file() {
            missing.push(format!("missing {}", bin_path.display()));
        }
        let vsix_path = pdir.join("ide").join("ecollm-statusbar.vsix");
        match fs::metadata(&vsix_path) {
            Ok(meta) if meta.len() > 0 => vsix_size = meta.len(),
            Ok(_) => missing.push(format!("empty VSIX at {}", vsix_path.display())),
            Err(_) => missing.push(format!("missing {}", vsix_path.display())),
        }
        for manifest in ["plugin.json", "hooks.json", "mcp_config.json"] {
            let mpath = pdir.join(manifest);
            if !mpath.is_file() {
                missing.push(format!("missing {}", mpath.display()));
            }
        }
    } else {
        missing.push("could not resolve plugin directory".to_string());
    }

    let mut installed_ext: Option<PathBuf> = None;
    if let Some(ref ext_dir) = ctx.ide_extensions_dir {
        installed_ext = find_installed_ide_extension(ext_dir);
    }
    if installed_ext.is_none() && env::var("ECOLLM_IDE_EXTENSIONS_DIR").is_err() {
        for fallback in fallback_ide_extensions_dirs() {
            if let Some(found) = find_installed_ide_extension(&fallback) {
                installed_ext = Some(found);
                break;
            }
        }
    }
    if installed_ext.is_none() {
        let target = ctx
            .ide_extensions_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "extensions dir".to_string());
        missing.push(format!(
            "installed IDE extension ecollm.ecollm-statusbar-* not found in {target}"
        ));
    }

    if missing.is_empty() {
        DoctorCheck {
            name: "plugin_and_vsix".to_string(),
            status: DoctorCheckStatus::Pass,
            message: format!(
                "plugin={}, vsix={} bytes, ide_ext={}",
                plugin_dir_str,
                vsix_size,
                installed_ext
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default()
            ),
            details: Some(serde_json::json!({
                "plugin_dir": plugin_dir_str,
                "vsix_bytes": vsix_size,
                "installed_extension": installed_ext.map(|p| p.display().to_string()),
            })),
        }
    } else {
        DoctorCheck {
            name: "plugin_and_vsix".to_string(),
            status: DoctorCheckStatus::Fail,
            message: missing.join("; "),
            details: Some(serde_json::json!({
                "plugin_dir": plugin_dir_str,
                "missing": missing,
            })),
        }
    }
}

fn check_gauge_json_roundtrip(
    ctx: &DoctorContext,
    cfg: &Config,
    oc_installed: bool,
    oc_version: Option<String>,
    oc_stats: &opencode::OpenCodeTodayStats,
    oc_stats_warn: Option<&str>,
) -> DoctorCheck {
    let entries = metrics::read_metrics(&ctx.data_dir);
    let summary = metrics::compute_stats(&entries, None);
    let snapshot = metrics::build_gauge_snapshot_readonly(
        cfg,
        &summary,
        oc_installed,
        oc_version,
        oc_stats,
        oc_stats_warn,
        ctx.brain_dir.as_deref(),
        &ctx.data_dir,
    );

    match serde_json::to_value(&snapshot) {
        Ok(val) => {
            let required_keys = [
                "daily_quota_tokens",
                "agy_quota_calibrated",
                "agy_mode",
                "zone",
                "warnings",
                "errors",
                "opencode_health",
                "opencode_stats",
                "window",
            ];
            let missing_keys: Vec<&str> = required_keys
                .iter()
                .copied()
                .filter(|k| val.get(*k).is_none())
                .collect();
            if missing_keys.is_empty() {
                DoctorCheck {
                    name: "gauge_json_roundtrip".to_string(),
                    status: DoctorCheckStatus::Pass,
                    message: format!(
                        "agy_mode={}, zone={}, warnings={}, errors={}",
                        snapshot.agy_mode,
                        snapshot.zone,
                        snapshot.warnings.len(),
                        snapshot.errors.len()
                    ),
                    details: Some(serde_json::json!({
                        "agy_mode": snapshot.agy_mode,
                        "zone": snapshot.zone,
                        "warnings": snapshot.warnings,
                        "errors": snapshot.errors,
                    })),
                }
            } else {
                DoctorCheck {
                    name: "gauge_json_roundtrip".to_string(),
                    status: DoctorCheckStatus::Fail,
                    message: format!("missing schema fields: {}", missing_keys.join(", ")),
                    details: None,
                }
            }
        }
        Err(e) => DoctorCheck {
            name: "gauge_json_roundtrip".to_string(),
            status: DoctorCheckStatus::Fail,
            message: format!("failed to serialize GaugeSnapshot: {e}"),
            details: None,
        },
    }
}

fn check_hook_self_test(ctx: &DoctorContext) -> DoctorCheck {
    let sample_hook = r#"{"conversationId":"doctor-e2e","toolCall":{"name":"run_command","args":{"CommandLine":"git status"}}}"#;
    let exe = env::current_exe().unwrap_or_else(|_| Path::new("ecollm").to_path_buf());
    let out = hooks::handle_pre_tool_payload(sample_hook, &Config::default(), &exe, &ctx.data_dir);
    let hook_ok = out.decision == "allow" && out.overwrite.is_some();
    if hook_ok {
        DoctorCheck {
            name: "hook_self_test".to_string(),
            status: DoctorCheckStatus::Pass,
            message: "pre-tool wrapper serialization succeeded".to_string(),
            details: None,
        }
    } else {
        DoctorCheck {
            name: "hook_self_test".to_string(),
            status: DoctorCheckStatus::Fail,
            message: format!(
                "pre-tool wrapper failed (decision={}, has_overwrite={})",
                out.decision,
                out.overwrite.is_some()
            ),
            details: None,
        }
    }
}

pub fn run_doctor_e2e_with_context(ctx: &DoctorContext) -> DoctorE2eReport {
    let (cfg_check, cfg) = check_config_data_dir(ctx);
    let agy_check = check_agy_transcripts(ctx, &cfg);
    let (oc_check, oc_installed, oc_version, oc_stats, oc_stats_warn) =
        check_opencode_stats_and_health(ctx, &cfg);
    let plugin_check = check_plugin_and_vsix(ctx);
    let gauge_check = check_gauge_json_roundtrip(
        ctx,
        &cfg,
        oc_installed,
        oc_version,
        &oc_stats,
        oc_stats_warn.as_deref(),
    );
    let hook_check = check_hook_self_test(ctx);

    let checks = vec![
        cfg_check,
        agy_check,
        oc_check,
        plugin_check,
        gauge_check,
        hook_check,
    ];
    let pass_count = checks
        .iter()
        .filter(|c| c.status == DoctorCheckStatus::Pass)
        .count();
    let warn_count = checks
        .iter()
        .filter(|c| c.status == DoctorCheckStatus::Warn)
        .count();
    let fail_count = checks
        .iter()
        .filter(|c| c.status == DoctorCheckStatus::Fail)
        .count();
    let ok = fail_count == 0;
    let exit_code = if ok { 0 } else { 1 };
    let summary = format!(
        "{pass_count} PASS, {warn_count} WARN, {fail_count} FAIL (exit_code={exit_code})"
    );

    DoctorE2eReport {
        ok,
        exit_code,
        read_only: true,
        checks,
        summary,
    }
}

fn home_base_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let var = "USERPROFILE";
    #[cfg(not(windows))]
    let var = "HOME";

    env::var(var)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn resolve_global_plugin_dir() -> Option<PathBuf> {
    if let Ok(dir) = env::var("ECOLLM_PLUGIN_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    home_base_dir().map(|b| b.join(".gemini").join("config").join("plugins").join("ecollm"))
}

fn resolve_ide_extensions_dir() -> Option<PathBuf> {
    if let Ok(dir) = env::var("ECOLLM_IDE_EXTENSIONS_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    home_base_dir().map(|b| b.join(".antigravity-ide").join("extensions"))
}

fn fallback_ide_extensions_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(base) = home_base_dir() {
        dirs.push(base.join(".vscode").join("extensions"));
    }
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Mutex;

    static NEXT_ID: AtomicU64 = AtomicU64::new(1);
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn unique_tmp_dir(prefix: &str) -> PathBuf {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!("{prefix}_{}_{}", std::process::id(), id));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_mock_opencode(dir: &Path, name: &str, body_lines: &[&str]) -> String {
        #[cfg(windows)]
        {
            let path = dir.join(format!("{name}.cmd"));
            let mut content = String::from("@echo off\r\n");
            for line in body_lines {
                content.push_str(line);
                content.push_str("\r\n");
            }
            fs::write(&path, content).unwrap();
            path.to_string_lossy().to_string()
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = dir.join(format!("{name}.sh"));
            let mut content = String::from("#!/bin/sh\n");
            for line in body_lines {
                content.push_str(line);
                content.push('\n');
            }
            fs::write(&path, content).unwrap();
            let mut perms = fs::metadata(&path).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&path, perms).unwrap();
            path.to_string_lossy().to_string()
        }
    }

    fn setup_valid_fixture_context(root: &Path) -> DoctorContext {
        let data_dir = root.join("data");
        let brain_dir = root.join("brain");
        let plugin_dir = root.join("plugin");
        let ide_ext_dir = root.join("ide_extensions");
        let bin_dir = root.join("mock_bin");

        fs::create_dir_all(&data_dir).unwrap();
        fs::create_dir_all(&bin_dir).unwrap();

        let logs = brain_dir
            .join("conv-1")
            .join(".system_generated")
            .join("logs");
        fs::create_dir_all(&logs).unwrap();
        let ts = (Utc::now() - Duration::minutes(10)).to_rfc3339();
        fs::write(
            logs.join("transcript.jsonl"),
            format!(
                "{{\"step_index\":0,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"{ts}\",\"model\":\"gemini-4\",\"input_tokens\":2000,\"output_tokens\":400}}\n"
            ),
        )
        .unwrap();

        fs::create_dir_all(plugin_dir.join("bin")).unwrap();
        fs::create_dir_all(plugin_dir.join("ide")).unwrap();
        let exe_name = if cfg!(windows) {
            "ecollm.exe"
        } else {
            "ecollm"
        };
        fs::write(plugin_dir.join("bin").join(exe_name), b"stub-bin").unwrap();
        fs::write(
            plugin_dir.join("ide").join("ecollm-statusbar.vsix"),
            b"PK\x03\x04stub-vsix",
        )
        .unwrap();
        fs::write(plugin_dir.join("plugin.json"), b"{}").unwrap();
        fs::write(plugin_dir.join("hooks.json"), b"{}").unwrap();
        fs::write(plugin_dir.join("mcp_config.json"), b"{}").unwrap();

        fs::create_dir_all(ide_ext_dir.join("ecollm.ecollm-statusbar-0.1.0")).unwrap();

        #[cfg(windows)]
        let oc_bin = write_mock_opencode(
            &bin_dir,
            "opencode",
            &[
                "if \"%1\"==\"--version\" (echo opencode v2.5.1& exit /b 0)",
                "echo {\"sessions\":1,\"prompts\":2,\"steps\":3,\"cost\":0.1,\"tokens\":{\"input\":500,\"output\":200,\"reasoning\":50,\"cache\":{\"read\":100,\"write\":0}},\"models\":[]}",
                "exit /b 0",
            ],
        );
        #[cfg(not(windows))]
        let oc_bin = write_mock_opencode(
            &bin_dir,
            "opencode",
            &[
                "if [ \"$1\" = \"--version\" ]; then echo 'opencode v2.5.1'; exit 0; fi",
                "echo '{\"sessions\":1,\"prompts\":2,\"steps\":3,\"cost\":0.1,\"tokens\":{\"input\":500,\"output\":200,\"reasoning\":50,\"cache\":{\"read\":100,\"write\":0}},\"models\":[]}'",
                "exit 0",
            ],
        );

        DoctorContext {
            data_dir,
            brain_dir: Some(brain_dir),
            plugin_dir: Some(plugin_dir),
            ide_extensions_dir: Some(ide_ext_dir),
            opencode_bin_override: Some(oc_bin),
        }
    }

    #[test]
    fn doctor_e2e_readonly_guarantee_and_pass() {
        let root = unique_tmp_dir("ecollm_doc_pass");
        let ctx = setup_valid_fixture_context(&root);

        let report = run_doctor_e2e_with_context(&ctx);
        assert!(report.ok, "report failed: {report:?}");
        assert_eq!(report.exit_code, 0);
        assert!(report.read_only);
        assert_eq!(report.checks.len(), 6);
        for check in &report.checks {
            assert_eq!(
                check.status,
                DoctorCheckStatus::Pass,
                "check {} was not PASS: {:?}",
                check.name,
                check
            );
        }

        // Verify zero runtime files created in data_dir
        for fname in [
            "config.json",
            "quota_windows.json",
            "transcript_cache.json",
            "metrics.jsonl",
            "opencode_cooldown.json",
            ".ecollm_state.json",
        ] {
            assert!(
                !ctx.data_dir.join(fname).exists(),
                "doctor --e2e must not create {fname}"
            );
        }

        // Pre-seed config.json and verify it is not mutated
        let cfg_bytes = br#"{"daily_quota_tokens":0,"agy_quota_calibrated":false}"#;
        fs::write(ctx.data_dir.join("config.json"), cfg_bytes).unwrap();
        let report2 = run_doctor_e2e_with_context(&ctx);
        assert_eq!(report2.exit_code, 0);
        assert_eq!(fs::read(ctx.data_dir.join("config.json")).unwrap(), cfg_bytes);
        assert!(!ctx.data_dir.join("transcript_cache.json").exists());
        assert!(!ctx.data_dir.join("quota_windows.json").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn doctor_e2e_active_429_cooldown_warns_and_exits_zero() {
        let root = unique_tmp_dir("ecollm_doc_429");
        let mut ctx = setup_valid_fixture_context(&root);

        // Make OpenCode fail with 429 too to ensure cooldown still warns cleanly without failing
        #[cfg(windows)]
        let fail_bin = write_mock_opencode(
            &root.join("mock_bin"),
            "opencode_429",
            &[
                "if \"%1\"==\"--version\" (echo opencode v2.5.1& exit /b 0)",
                "echo 429 Free usage limit reached 1>&2",
                "exit /b 1",
            ],
        );
        #[cfg(not(windows))]
        let fail_bin = write_mock_opencode(
            &root.join("mock_bin"),
            "opencode_429",
            &[
                "if [ \"$1\" = \"--version\" ]; then echo 'opencode v2.5.1'; exit 0; fi",
                "echo '429 Free usage limit reached' >&2",
                "exit 1",
            ],
        );
        ctx.opencode_bin_override = Some(fail_bin);

        let until = (Utc::now() + Duration::minutes(35)).to_rfc3339();
        let cooldown_json = serde_json::json!({
            "active_until": until,
            "reason": "Free usage limit reached",
            "model": "opencode/big-pickle",
            "status_code": 429,
            "retry_after_ms": 2100000,
            "recorded_at": Utc::now().to_rfc3339()
        });
        fs::write(
            ctx.data_dir.join("opencode_cooldown.json"),
            serde_json::to_string_pretty(&cooldown_json).unwrap(),
        )
        .unwrap();

        let report = run_doctor_e2e_with_context(&ctx);
        assert!(report.ok, "active 429 cooldown must not fail: {report:?}");
        assert_eq!(report.exit_code, 0);

        let oc_check = report
            .checks
            .iter()
            .find(|c| c.name == "opencode_stats_and_health")
            .unwrap();
        assert_eq!(oc_check.status, DoctorCheckStatus::Warn);
        assert!(oc_check.message.contains("429 cooldown"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn doctor_e2e_corrupted_json_state_fails() {
        let root = unique_tmp_dir("ecollm_doc_bad_cfg");
        let ctx = setup_valid_fixture_context(&root);

        fs::write(ctx.data_dir.join("config.json"), b"{corrupted json").unwrap();
        let report = run_doctor_e2e_with_context(&ctx);
        assert!(!report.ok);
        assert_eq!(report.exit_code, 1);
        let cfg_check = report
            .checks
            .iter()
            .find(|c| c.name == "config_data_dir")
            .unwrap();
        assert_eq!(cfg_check.status, DoctorCheckStatus::Fail);
        assert!(cfg_check.message.contains("config.json"));

        // Fix config.json, corrupt opencode_cooldown.json -> still FAIL
        fs::write(ctx.data_dir.join("config.json"), b"{}").unwrap();
        fs::write(ctx.data_dir.join("opencode_cooldown.json"), b"not json").unwrap();
        let report_cd = run_doctor_e2e_with_context(&ctx);
        assert_eq!(report_cd.exit_code, 1);
        let cd_check = report_cd
            .checks
            .iter()
            .find(|c| c.name == "config_data_dir")
            .unwrap();
        assert_eq!(cd_check.status, DoctorCheckStatus::Fail);
        assert!(cd_check.message.contains("opencode_cooldown.json"));

        // Remove cooldown, corrupt quota_windows.json -> still FAIL
        fs::remove_file(ctx.data_dir.join("opencode_cooldown.json")).unwrap();
        fs::write(ctx.data_dir.join("quota_windows.json"), b"{bad").unwrap();
        let report_qw = run_doctor_e2e_with_context(&ctx);
        assert_eq!(report_qw.exit_code, 1);
        let qw_check = report_qw
            .checks
            .iter()
            .find(|c| c.name == "config_data_dir")
            .unwrap();
        assert_eq!(qw_check.status, DoctorCheckStatus::Fail);
        assert!(qw_check.message.contains("quota_windows.json"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn doctor_e2e_corrupted_transcript_warns_and_missing_opencode_fails() {
        let root = unique_tmp_dir("ecollm_doc_edges");
        let mut ctx = setup_valid_fixture_context(&root);

        // Append corrupted line to transcript.jsonl -> agy_transcripts warns, exit_code remains 0
        let transcript = ctx
            .brain_dir
            .as_ref()
            .unwrap()
            .join("conv-1")
            .join(".system_generated")
            .join("logs")
            .join("transcript.jsonl");
        let mut raw = fs::read(&transcript).unwrap();
        raw.extend_from_slice(b"{bad line\n");
        fs::write(&transcript, raw).unwrap();

        let report_warn = run_doctor_e2e_with_context(&ctx);
        assert_eq!(report_warn.exit_code, 0);
        let agy_check = report_warn
            .checks
            .iter()
            .find(|c| c.name == "agy_transcripts")
            .unwrap();
        assert_eq!(agy_check.status, DoctorCheckStatus::Warn);
        assert!(agy_check.message.contains("skipped_corrupted_lines=1"));

        // Missing OpenCode while enabled -> FAIL
        ctx.opencode_bin_override = Some("missing".to_string());
        let report_missing_oc = run_doctor_e2e_with_context(&ctx);
        assert_eq!(report_missing_oc.exit_code, 1);
        let oc_check = report_missing_oc
            .checks
            .iter()
            .find(|c| c.name == "opencode_stats_and_health")
            .unwrap();
        assert_eq!(oc_check.status, DoctorCheckStatus::Fail);

        let _ = fs::remove_dir_all(&root);
    }

    struct EnvRestore(&'static str, Option<String>);
    impl Drop for EnvRestore {
        fn drop(&mut self) {
            match &self.1 {
                Some(v) => env::set_var(self.0, v),
                None => env::remove_var(self.0),
            }
        }
    }

    #[test]
    fn env_overrides_brain_dir_and_opencode_bin() {
        let _guard = ENV_LOCK.lock().unwrap();
        let root = unique_tmp_dir("ecollm_env_overrides");
        let _r1 = EnvRestore("ECOLLM_AGY_BRAIN_DIR", env::var("ECOLLM_AGY_BRAIN_DIR").ok());
        let _r2 = EnvRestore("ECOLLM_OPENCODE_BIN", env::var("ECOLLM_OPENCODE_BIN").ok());

        let brain = root.join("custom_brain");
        fs::create_dir_all(&brain).unwrap();
        env::set_var("ECOLLM_AGY_BRAIN_DIR", &brain);
        assert_eq!(antigravity_brain_dir().as_deref(), Some(brain.as_path()));

        env::set_var("ECOLLM_OPENCODE_BIN", "none");
        let cfg = Config::default();
        assert!(opencode::detect_opencode(&cfg).is_none());
        assert!(!opencode::has_opencode_binary(&cfg));

        let _ = fs::remove_dir_all(&root);
    }
}
