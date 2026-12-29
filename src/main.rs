mod cache;
mod config;
mod doctor;
mod exec;
mod filters;
mod hooks;
mod init;
mod mcp;
mod metrics;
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
        /// Run non-mutating live end-to-end verification (AGY + VSIX + Gauge JSON)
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
    /// Run the EcoLLM stdio MCP server
    Mcp,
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
        /// Antigravity rolling quota window in hours
        #[arg(long)]
        agy_window_hours: Option<u64>,
        /// Delete persisted rolling-window starts (resets window)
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
                println!("EcoLLM profile set to: {}", cfg.profile);
            } else {
                println!("Current EcoLLM profile: {}", cfg.profile);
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
        Commands::Gauge { action, json } => {
            let data_dir = resolve_data_dir();
            match action {
                Some(GaugeAction::Set {
                    agy_quota,
                    agy_window_hours,
                    reset_windows,
                }) => {
                    let mut cfg = load_config(&data_dir);
                    if let Some(q) = agy_quota {
                        cfg.daily_quota_tokens = q;
                        cfg.agy_quota_calibrated = q > 0;
                    }
                    if let Some(h) = agy_window_hours {
                        cfg.agy_window_hours = h.max(1);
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
