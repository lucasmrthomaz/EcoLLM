use crate::cache;
use crate::config::{load_config, resolve_data_dir, Profile};
use crate::filters;
use crate::metrics::{self, MetricEntry};
use crate::tokens;
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use std::io::{self, Read};
use std::process::Command;
use std::time::Instant;

#[derive(Debug, Clone, Copy)]
pub enum ShellKind {
    Pwsh,
    Sh,
}

pub fn run_exec(shell: ShellKind, b64: &str, conversation_id: Option<String>) -> i32 {
    let decoded_bytes = match B64.decode(b64.trim()) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("ecollm: failed to decode base64 command: {e}");
            return 2;
        }
    };
    let command = match String::from_utf8(decoded_bytes) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ecollm: command is not valid UTF-8: {e}");
            return 2;
        }
    };

    let data_dir = resolve_data_dir();
    let cfg = load_config(&data_dir);

    let start = Instant::now();
    let output_res = match shell {
        ShellKind::Pwsh => Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &command])
            .output(),
        ShellKind::Sh => Command::new("sh").args(["-c", &command]).output(),
    };

    let output = match output_res {
        Ok(o) => o,
        Err(e) => {
            eprintln!("ecollm: failed to spawn shell: {e}");
            return 127;
        }
    };

    let duration_ms = start.elapsed().as_millis() as u64;
    let exit_code = output.status.code().unwrap_or(1);

    let stdout_str = String::from_utf8_lossy(&output.stdout);
    let stderr_str = String::from_utf8_lossy(&output.stderr);
    let raw = if stderr_str.is_empty() {
        stdout_str.into_owned()
    } else if stdout_str.is_empty() {
        stderr_str.into_owned()
    } else {
        format!("{}\n{}", stdout_str.trim_end_matches('\n'), stderr_str)
    };

    if cfg.profile == Profile::Passthrough {
        print!("{raw}");
        return exit_code;
    }

    let raw_tokens = tokens::estimate_tokens(&raw);
    let filtered = filters::apply_filters(&command, &raw, exit_code, cfg.profile);
    let comp_tokens = tokens::estimate_tokens(&filtered.output);
    let saved_tokens = raw_tokens.saturating_sub(comp_tokens);

    let mut cache_id: Option<String> = None;
    let mut final_print = filtered.output.clone();

    if saved_tokens > 0 && filtered.compressed {
        if let Ok(id) = cache::save_raw(&data_dir, &raw, &cfg) {
            let pct = ((saved_tokens as f64 / raw_tokens.max(1) as f64) * 100.0).round() as usize;
            if !final_print.is_empty() && !final_print.ends_with('\n') {
                final_print.push('\n');
            }
            final_print.push_str(&format!(
                "[ecollm: -{pct}% ({raw_tokens} -> {comp_tokens} tok) | raw: ecollm raw {id}]"
            ));
            cache_id = Some(id);
        }
    }

    let preview: String = command.split_whitespace().collect::<Vec<_>>().join(" ");
    let preview_trunc: String = preview.chars().take(80).collect();

    let entry = MetricEntry {
        timestamp: metrics::now_iso(),
        conversation_id,
        category: filtered.category.to_string(),
        command_preview: preview_trunc,
        raw_bytes: raw.len(),
        compressed_bytes: final_print.len(),
        raw_tokens,
        compressed_tokens: comp_tokens,
        saved_tokens,
        exit_code,
        duration_ms,
        cache_id,
    };
    let _ = metrics::log_metric(&data_dir, &entry);

    if !final_print.is_empty() {
        println!("{final_print}");
    }
    exit_code
}

pub fn run_compress(command: &str, exit_code: i32) -> i32 {
    let mut raw = String::new();
    if let Err(e) = io::stdin().read_to_string(&mut raw) {
        eprintln!("ecollm: failed to read stdin: {e}");
        return 1;
    }

    let data_dir = resolve_data_dir();
    let cfg = load_config(&data_dir);
    let raw_tokens = tokens::estimate_tokens(&raw);
    let filtered = filters::apply_filters(command, &raw, exit_code, cfg.profile);
    let comp_tokens = tokens::estimate_tokens(&filtered.output);
    let saved_tokens = raw_tokens.saturating_sub(comp_tokens);

    let mut out = filtered.output;
    if saved_tokens > 0 && filtered.compressed {
        let pct = ((saved_tokens as f64 / raw_tokens.max(1) as f64) * 100.0).round() as usize;
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!(
            "[ecollm: -{pct}% ({raw_tokens} -> {comp_tokens} tok)]"
        ));
    }

    println!("{out}");
    0
}
