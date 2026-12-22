use crate::config::Config;
use crate::opencode::client::is_server_reachable;
use crate::opencode::DelegateOptions;
use std::path::Path;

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
