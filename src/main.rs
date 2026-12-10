mod cache;
mod config;
mod doctor;
mod exec;
mod filters;
mod hooks;
mod init;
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
    Doctor,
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
                cfg.profile = p;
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
        Commands::Doctor => doctor::run_doctor(),
        Commands::Init {
            profile,
            no_path,
            uninstall,
        } => init::run_init(profile, no_path, uninstall),
    };
    process::exit(code);
}
