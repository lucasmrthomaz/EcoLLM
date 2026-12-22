mod cache;
mod config;
mod doctor;
mod exec;
mod filters;
mod handoff;
mod hooks;
mod init;
mod mcp;
mod metrics;
mod opencode;
mod tokens;

use clap::{Parser, Subcommand, ValueEnum};
use config::{load_config, resolve_data_dir, save_config, Profile};
use exec::ShellKind;
use std::process;

#[derive(Parser)]
#[command(name = "ecollm", version, about = "EcoLLM Token Saver CLI and Antigravity Plugin")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Execute a base64-encoded shell command and compress its output
    Exec {
        #[arg(long, value_enum)]
        shell: ShellArg,
        #[arg(long)]
        b64: String,
        #[arg(long)]
        conversation_id: Option<String>,
    },
    /// Compress stdin directly for standalone testing or piping
    Compress {
        #[arg(long, default_value = "generic")]
        command: String,
        #[arg(long, default_value_t = 0)]
        exit_code: i32,
    },
    /// Antigravity lifecycle hook handlers
    Hook {
        #[command(subcommand)]
        event: HookEvent,
    },
    /// Show token savings statistics
    Stats {
        #[arg(long)]
        json: bool,
        #[arg(long)]
        conversation: Option<String>,
    },
    /// Retrieve full uncompressed output from cache
    Raw {
        /// Cache ID (e.g. from [raw: ecollm raw <id>])
        id: Option<String>,
        /// List recent cached outputs
        #[arg(long)]
        list: bool,
    },
    /// View or switch the active compression profile
    Mode {
        #[arg(value_enum)]
        profile: Option<Profile>,
    },
    /// Verify EcoLLM configuration, plugin files, and hook health
    Doctor {
        /// Run non-mutating live end-to-end verification (AGY + OpenCode + VSIX + Gauge JSON)
        #[arg(long)]
        e2e: bool,
        /// Emit structured JSON report (with --e2e)
        #[arg(long)]
        json: bool,
    },
    /// Install or update the EcoLLM Antigravity plugin, config, and PATH
    Init {
        /// Initial or updated compression profile
        #[arg(long, value_enum)]
        profile: Option<Profile>,
        /// Skip adding EcoLLM bin directory to User PATH
        #[arg(long)]
        no_path: bool,
        /// Remove the installed EcoLLM plugin bundle
        #[arg(long)]
        uninstall: bool,
    },
    /// Run the EcoLLM OpenCode stdio MCP server
    Mcp,
    /// Delegate a task to the local OpenCode agent and return a compact summary
    Delegate {
        /// Task prompt for OpenCode
        task: String,
        /// Target workspace directory
        #[arg(long)]
        dir: Option<String>,
        /// Optional complexity tier (fast, default, deep)
        #[arg(long)]
        complexity: Option<String>,
        /// Optional provider/model#variant override
        #[arg(long)]
        model: Option<String>,
        /// Optional git worktree name (or 'auto') for isolated execution (v2+)
        #[arg(long)]
        worktree: Option<String>,
        /// Run session as archived (defaults to config)
        #[arg(long)]
        archived: Option<bool>,
        /// Fork the session before continuing
        #[arg(long)]
        fork: bool,
        /// Attach file(s) to the prompt
        #[arg(long = "file", short = 'f')]
        files: Vec<String>,
        /// Explicit OpenCode session ID to continue
        #[arg(long)]
        session: Option<String>,
        /// Start a fresh OpenCode session instead of continuing
        #[arg(long)]
        new_session: bool,
        /// Context from Antigravity (decisions, state, findings) to inject into the prompt
        #[arg(long)]
        context: Option<String>,
        /// Hard constraint OpenCode must respect (repeatable; persisted in the handoff ledger)
        #[arg(long = "constraint")]
        constraints: Vec<String>,
        /// Expected output or verification check (repeatable)
        #[arg(long = "expected")]
        expected_outputs: Vec<String>,
        /// Output structured JSON result
        #[arg(long)]
        json: bool,
    },
    /// Manage the OpenCode overlay integration
    Opencode {
        #[command(subcommand)]
        action: OpenCodeAction,
    },
    /// Show the EcoLLM quota gauge snapshot or adjust daily quotas
    Gauge {
        #[command(subcommand)]
        action: Option<GaugeAction>,
        /// Output the gauge snapshot as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum GaugeAction {
    /// Set daily token quotas and rolling quota-window lengths
    Set {
        /// Antigravity 5h quota in tokens (0 = tokens-only mode without fixed cap)
        #[arg(long)]
        agy_quota: Option<usize>,
        /// OpenCode daily quota in tokens (0 = Free)
        #[arg(long)]
        oc_quota: Option<usize>,
        /// Antigravity rolling quota window in hours
        #[arg(long)]
        agy_window_hours: Option<u64>,
        /// OpenCode rolling quota window in hours
        #[arg(long)]
        oc_window_hours: Option<u64>,
        /// Delete persisted rolling-window starts (resets both windows)
        #[arg(long)]
        reset_windows: bool,
    },
    /// Calibrate Antigravity 5h quota ceiling and reset timer from IDE "View Usage"
    Calibrate {
        /// Remaining percentage shown in Antigravity IDE View Usage (e.g. 82)
        #[arg(long)]
        remaining: Option<f64>,
        /// Reset countdown shown in Antigravity IDE View Usage (e.g. "4h 7m", "45m")
        #[arg(long)]
        resets_in: Option<String>,
        /// Plan preset: tokens (0), free (1.5M), pro (5.5M), ultra (20M)
        #[arg(long)]
        preset: Option<String>,
    },
}

#[derive(Subcommand)]
enum OpenCodeAction {
    /// Show OpenCode detection, background service, and overlay config
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Enable the OpenCode overlay
    On,
    /// Disable the OpenCode overlay
    Off,
    /// Configure OpenCode overlay settings
    Config {
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        model_fast: Option<String>,
        #[arg(long)]
        model_deep: Option<String>,
        #[arg(long)]
        server: Option<String>,
        #[arg(long)]
        binary: Option<String>,
        #[arg(long)]
        auto_approve: Option<bool>,
        #[arg(long)]
        continue_session: Option<bool>,
        #[arg(long)]
        archived: Option<bool>,
        #[arg(long)]
        enforce_delegation: Option<bool>,
        #[arg(long)]
        direct_edit_limit: Option<usize>,
        /// Max lines allowed for direct Antigravity edits without delegating (0 = strict)
        #[arg(long)]
        direct_edit_max_lines: Option<usize>,
        /// Comma-separated fallback models tried automatically on 429/quota errors
        #[arg(long)]
        fallback_models: Option<String>,
    },
    /// Clear any active 429/quota cooldown for the OpenCode overlay
    ResetCooldown,
    /// Inspect or clear the workspace handoff ledger
    Handoff {
        /// Delete the persisted ledger for the workspace
        #[arg(long)]
        clear: bool,
        /// Workspace directory (defaults to current directory)
        #[arg(long)]
        dir: Option<String>,
    },
    /// Manage the native OpenCode v2 background service
    Service {
        #[command(subcommand)]
        cmd: ServiceCmd,
    },
    /// Start a local headless OpenCode HTTP server (opencode serve)
    Serve {
        #[arg(long, default_value_t = 4096)]
        port: u16,
    },
}

#[derive(Subcommand)]
enum ServiceCmd {
    Start,
    Stop,
    Restart,
    Status,
}

#[derive(Clone, Copy, ValueEnum)]
enum ShellArg {
    Pwsh,
    Sh,
}

#[derive(Subcommand)]
enum HookEvent {
    PreTool,
    PreInvocation,
}

fn main() {
    let cli = Cli::parse();
    let code = match cli.command {
        Commands::Exec {
            shell,
            b64,
            conversation_id,
        } => {
            let kind = match shell {
                ShellArg::Pwsh => ShellKind::Pwsh,
                ShellArg::Sh => ShellKind::Sh,
            };
            exec::run_exec(kind, &b64, conversation_id)
        }
        Commands::Compress { command, exit_code } => exec::run_compress(&command, exit_code),
        Commands::Hook { event } => match event {
            HookEvent::PreTool => hooks::run_pre_tool(),
            HookEvent::PreInvocation => hooks::run_pre_invocation(),
        },
        Commands::Stats { json, conversation } => {
            let data_dir = resolve_data_dir();
            let entries = metrics::read_metrics(&data_dir);
            let summary = metrics::compute_stats(&entries, conversation.as_deref());
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&summary).unwrap_or_else(|_| "{}".to_string())
                );
            } else {
                print!("{}", metrics::format_stats_human(&summary));
            }
            0
        }
        Commands::Raw { id, list } => {
            let data_dir = resolve_data_dir();
            if list || id.is_none() {
                match cache::list_recent(&data_dir, 15) {
                    Ok(items) if items.is_empty() => {
                        println!("No cached raw outputs found.");
                        0
                    }
                    Ok(items) => {
                        for (cid, size) in items {
                            println!("{cid}  ({size} bytes)");
                        }
                        0
                    }
                    Err(e) => {
                        eprintln!("ecollm: failed to list cache: {e}");
                        1
                    }
                }
            } else if let Some(cid) = id {
                match cache::read_raw(&data_dir, &cid) {
                    Ok(content) => {
                        print!("{content}");
                        0
                    }
                    Err(e) => {
                        eprintln!("ecollm: failed to read raw cache '{cid}': {e}");
                        1
                    }
                }
            } else {
                0
            }
        }
        Commands::Mode { profile } => {
            let data_dir = resolve_data_dir();
            let mut cfg = load_config(&data_dir);
            if let Some(p) = profile {
                cfg.apply_profile(p);
                if let Err(e) = save_config(&data_dir, &cfg) {
                    eprintln!("ecollm: failed to save config: {e}");
                    process::exit(1);
                }
                println!(
                    "EcoLLM profile set to: {} (enforce_delegation={}, direct_edit_max_lines={})",
                    cfg.profile, cfg.opencode.enforce_delegation, cfg.opencode.direct_edit_max_lines
                );
            } else {
                println!(
                    "Current EcoLLM profile: {} (enforce_delegation={}, direct_edit_max_lines={})",
                    cfg.profile, cfg.opencode.enforce_delegation, cfg.opencode.direct_edit_max_lines
                );
            }
            0
        }
        Commands::Doctor { e2e, json } => {
            if e2e {
                doctor::run_doctor_e2e(json)
            } else {
                doctor::run_doctor()
            }
        }
        Commands::Init {
            profile,
            no_path,
            uninstall,
        } => init::run_init(profile, no_path, uninstall),
        Commands::Mcp => mcp::run_mcp_server(),
        Commands::Delegate {
            task,
            dir,
            complexity,
            model,
            worktree,
            archived,
            fork,
            files,
            session,
            new_session,
            context,
            constraints,
            expected_outputs,
            json,
        } => {
            let opts = opencode::DelegateOptions {
                task,
                dir,
                model,
                complexity,
                session_id: session,
                continue_session: None,
                new_session,
                worktree,
                archived,
                fork,
                files,
                context,
                constraints,
                expected_outputs,
            };
            match opencode::delegate_task(&opts) {
                Ok(res) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&res).unwrap_or_else(|_| "{}".to_string())
                        );
                    } else {
                        print!("{}", opencode::format_delegate_report(&res));
                    }
                    res.exit_code
                }
                Err(e) => {
                    eprintln!("ecollm: {e}");
                    1
                }
            }
        }
        Commands::Opencode { action } => {
            let data_dir = resolve_data_dir();
            match action {
                OpenCodeAction::Status { json } => {
                    let cwd = std::env::current_dir().ok();
                    let status = opencode::get_status(cwd.as_deref());
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&status)
                                .unwrap_or_else(|_| "{}".to_string())
                        );
                    } else {
                        println!("OpenCode Overlay Status");
                        println!("=======================");
                        println!("Installed       : {}", status.installed);
                        println!(
                            "Version         : {}",
                            status.version.as_deref().unwrap_or("n/a")
                        );
                        println!(
                            "Binary          : {}",
                            status.binary_path.as_deref().unwrap_or("not found")
                        );
                        println!(
                            "API generation  : {}",
                            status
                                .major_version
                                .map(|m| format!("v{m}"))
                                .unwrap_or_else(|| "n/a".to_string())
                        );
                        println!("Overlay enabled : {}", status.enabled);
                        println!("Native service  : running={}", status.service_running);
                        println!(
                            "Custom server   : {} (reachable={})",
                            status.server_url.as_deref().unwrap_or("auto (native service)"),
                            status.server_reachable
                        );
                        println!(
                            "Models (def/fast/deep): {} / {} / {}",
                            status.model.as_deref().unwrap_or("default"),
                            status.model_fast.as_deref().unwrap_or("default"),
                            status.model_deep.as_deref().unwrap_or("default")
                        );
                        println!("Auto-approve    : {}", status.auto_approve);
                        println!("Continue session: {}", status.continue_session);
                        println!("Archived default: {}", status.archived);
                        if let Some(ref sid) = status.workspace_session {
                            println!("Workspace sess  : {sid}");
                        }
                    }
                    0
                }
                OpenCodeAction::On => {
                    let mut cfg = load_config(&data_dir);
                    cfg.opencode.enabled = true;
                    if let Err(e) = save_config(&data_dir, &cfg) {
                        eprintln!("ecollm: failed to save config: {e}");
                        return;
                    }
                    println!("OpenCode overlay enabled.");
                    0
                }
                OpenCodeAction::Off => {
                    let mut cfg = load_config(&data_dir);
                    cfg.opencode.enabled = false;
                    if let Err(e) = save_config(&data_dir, &cfg) {
                        eprintln!("ecollm: failed to save config: {e}");
                        return;
                    }
                    println!("OpenCode overlay disabled.");
                    0
                }
                OpenCodeAction::Config {
                    model,
                    model_fast,
                    model_deep,
                    server,
                    binary,
                    auto_approve,
                    continue_session,
                    archived,
                    enforce_delegation,
                    direct_edit_limit,
                    direct_edit_max_lines,
                    fallback_models,
                } => {
                    let mut cfg = load_config(&data_dir);
                    if let Some(m) = model {
                        cfg.opencode.model = if m.trim().is_empty() { None } else { Some(m) };
                    }
                    if let Some(m) = model_fast {
                        cfg.opencode.model_fast = if m.trim().is_empty() { None } else { Some(m) };
                    }
                    if let Some(m) = model_deep {
                        cfg.opencode.model_deep = if m.trim().is_empty() { None } else { Some(m) };
                    }
                    if let Some(s) = server {
                        cfg.opencode.server_url = if s.trim().is_empty() { None } else { Some(s) };
                    }
                    if let Some(b) = binary {
                        cfg.opencode.binary_path = if b.trim().is_empty() { None } else { Some(b) };
                    }
                    if let Some(a) = auto_approve {
                        cfg.opencode.auto_approve = a;
                    }
                    if let Some(c) = continue_session {
                        cfg.opencode.continue_session = c;
                    }
                    if let Some(ar) = archived {
                        cfg.opencode.archived = ar;
                    }
                    if let Some(ed) = enforce_delegation {
                        cfg.opencode.enforce_delegation = ed;
                    }
                    if let Some(lim) = direct_edit_limit {
                        cfg.opencode.direct_edit_limit = lim;
                    }
                    if let Some(max_lines) = direct_edit_max_lines {
                        cfg.opencode.direct_edit_max_lines = max_lines;
                    }
                    if let Some(fb) = fallback_models {
                        cfg.opencode.fallback_models = fb
                            .split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect();
                    }
                    if let Err(e) = save_config(&data_dir, &cfg) {
                        eprintln!("ecollm: failed to save config: {e}");
                        return;
                    }
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&cfg.opencode)
                            .unwrap_or_else(|_| "{}".to_string())
                    );
                    0
                }
                OpenCodeAction::ResetCooldown => {
                    match opencode::clear_cooldown(&data_dir) {
                        Ok(()) => println!("OpenCode cooldown cleared."),
                        Err(e) => eprintln!("ecollm: failed to clear cooldown: {e}"),
                    }
                    0
                }
                OpenCodeAction::Handoff { clear, dir } => {
                    let work_dir = dir.map(std::path::PathBuf::from).unwrap_or_else(|| {
                        std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
                    });
                    if clear {
                        match handoff::clear_handoff(&data_dir, &work_dir) {
                            Ok(true) => println!(
                                "Cleared workspace handoff ledger for {}.",
                                work_dir.display()
                            ),
                            Ok(false) => println!(
                                "No workspace handoff ledger found for {}.",
                                work_dir.display()
                            ),
                            Err(e) => eprintln!("ecollm: failed to clear handoff ledger: {e}"),
                        }
                        return;
                    }

                    let ledger = handoff::load_handoff(&data_dir, &work_dir);
                    let path = data_dir.join("handoff").join(format!(
                        "{}.json",
                        handoff::workspace_hash(&work_dir)
                    ));
                    println!("Workspace  : {}", ledger.workspace_path);
                    println!("Ledger     : {}", path.display());
                    println!("Entries    : {}", ledger.entries.len());
                    println!(
                        "Session    : {}",
                        ledger.last_session_id.as_deref().unwrap_or("n/a")
                    );
                    if ledger.pinned_constraints.is_empty() {
                        println!("Constraints: none");
                    } else {
                        println!("Constraints ({}):", ledger.pinned_constraints.len());
                        for c in &ledger.pinned_constraints {
                            println!("  - {c}");
                        }
                    }
                    if !ledger.entries.is_empty() {
                        println!("Recent turns:");
                        for entry in ledger.entries.iter().rev().take(5) {
                            println!(
                                "  [{}] {} ({})",
                                if entry.ok { "ok" } else { "error" },
                                entry.task_summary,
                                entry.timestamp
                            );
                            if !entry.outcome_summary.trim().is_empty() {
                                let outcome: String =
                                    entry.outcome_summary.chars().take(160).collect();
                                println!("      outcome: {outcome}");
                            }
                        }
                    }
                    0
                }
                OpenCodeAction::Service { cmd } => {
                    let cfg = load_config(&data_dir);
                    let Some(detected) = opencode::detect_opencode(&cfg) else {
                        eprintln!("ecollm: OpenCode binary not found.");
                        process::exit(1);
                    };
                    let sub = match cmd {
                        ServiceCmd::Start => "start",
                        ServiceCmd::Stop => "stop",
                        ServiceCmd::Restart => "restart",
                        ServiceCmd::Status => "status",
                    };
                    let args = vec!["service".to_string(), sub.to_string()];
                    match opencode::build_opencode_command(&detected.path, &args).status() {
                        Ok(s) => s.code().unwrap_or(0),
                        Err(e) => {
                            eprintln!("ecollm: failed to run opencode service {sub}: {e}");
                            1
                        }
                    }
                }
                OpenCodeAction::Serve { port } => {
                    let cfg = load_config(&data_dir);
                    let Some(detected) = opencode::detect_opencode(&cfg) else {
                        eprintln!("ecollm: OpenCode binary not found.");
                        return;
                    };
                    let args = vec![
                        "serve".to_string(),
                        "--port".to_string(),
                        port.to_string(),
                    ];
                    println!("Starting OpenCode HTTP server on http://127.0.0.1:{port} ...");
                    let status = opencode::build_opencode_command(&detected.path, &args).status();
                    match status {
                        Ok(s) => s.code().unwrap_or(0),
                        Err(e) => {
                            eprintln!("ecollm: failed to start opencode serve: {e}");
                            1
                        }
                    }
                }
            }
        }
        Commands::Gauge { action, json } => {
            let data_dir = resolve_data_dir();
            match action {
                Some(GaugeAction::Set {
                    agy_quota,
                    oc_quota,
                    agy_window_hours,
                    oc_window_hours,
                    reset_windows,
                }) => {
                    let mut cfg = load_config(&data_dir);
                    if let Some(q) = agy_quota {
                        cfg.daily_quota_tokens = q;
                        cfg.agy_quota_calibrated = q > 0;
                    }
                    if let Some(q) = oc_quota {
                        cfg.opencode_daily_quota_tokens = q;
                    }
                    if let Some(h) = agy_window_hours {
                        cfg.agy_window_hours = h.max(1);
                    }
                    if let Some(h) = oc_window_hours {
                        cfg.oc_window_hours = h.max(1);
                    }
                    if let Err(e) = save_config(&data_dir, &cfg) {
                        eprintln!("ecollm: failed to save config: {e}");
                        return;
                    }
                    if reset_windows {
                        let path = metrics::quota_windows_path(&data_dir);
                        if path.exists() {
                            if let Err(e) = std::fs::remove_file(&path) {
                                eprintln!(
                                    "ecollm: warning: failed to reset quota windows at {}: {e}",
                                    path.display()
                                );
                            }
                        }
                    }
                    let (snapshot, _concise) = mcp::build_gauge_json();
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&snapshot)
                            .unwrap_or_else(|_| "{}".to_string())
                    );
                    0
                }
                Some(GaugeAction::Calibrate {
                    remaining,
                    resets_in,
                    preset,
                }) => {
                    let mut cfg = load_config(&data_dir);
                    if let Some(ref p) = preset {
                        if let Err(e) = metrics::apply_agy_preset(&mut cfg, p) {
                            eprintln!("ecollm: {e}");
                            process::exit(1);
                        }
                    }
                    if remaining.is_some() || resets_in.is_some() {
                        match metrics::calibrate_agy_quota(
                            &data_dir,
                            &mut cfg,
                            remaining,
                            resets_in.as_deref(),
                        ) {
                            Ok(note) => eprintln!("ecollm: calibrated ({note})"),
                            Err(e) => {
                                eprintln!("ecollm: {e}");
                                process::exit(1);
                            }
                        }
                    } else if preset.is_none() {
                        eprintln!("ecollm: provide --remaining <pct>, --resets-in <dur>, or --preset <tokens|free|pro|ultra>");
                        process::exit(1);
                    }
                    if let Err(e) = save_config(&data_dir, &cfg) {
                        eprintln!("ecollm: failed to save config: {e}");
                        process::exit(1);
                    }
                    let (snapshot, _concise) = mcp::build_gauge_json();
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&snapshot)
                            .unwrap_or_else(|_| "{}".to_string())
                    );
                    0
                }
                None => {
                    let (snapshot, concise) = mcp::build_gauge_json();
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&snapshot)
                                .unwrap_or_else(|_| "{}".to_string())
                        );
                    } else {
                        println!("{concise}");
                    }
                    0
                }
            }
        }
    };
    process::exit(code);
}
