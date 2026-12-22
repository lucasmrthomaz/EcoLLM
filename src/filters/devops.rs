use crate::config::Profile;

/// Semantic filter for DevOps CLIs (`docker`, `kubectl`, `gh`, `helm`, `terraform`).
/// Strips noisy layer progress / download bars / repetitive SHA lines while preserving
/// errors, warnings, URLs, resource names, and summary lines.
pub fn filter_devops(raw: &str, exit_code: i32, profile: Profile) -> String {
    let lines: Vec<&str> = raw.lines().collect();
    if lines.len() <= 16 {
        return raw.to_string();
    }

    let max_keep = match profile {
        Profile::Aggressive => 35,
        Profile::Balanced => 70,
        Profile::Passthrough => return raw.to_string(),
    };

    let mut kept: Vec<String> = Vec::new();
    let mut dropped_noise = 0usize;

    for line in &lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();

        // Always keep errors, warnings, failures, URLs, and summary markers
        let is_signal = lower.contains("error")
            || lower.contains("failed")
            || lower.contains("fatal")
            || lower.contains("panic")
            || lower.contains("warning")
            || lower.contains("denied")
            || lower.contains("unauthorized")
            || lower.contains("http://")
            || lower.contains("https://")
            || lower.starts_with("plan:")
            || lower.starts_with("apply complete!")
            || lower.starts_with("destroy complete!")
            || lower.starts_with("successfully ")
            || lower.starts_with("naming to ")
            || lower.starts_with("exporting to ");

        if is_signal {
            kept.push(trimmed.to_string());
            continue;
        }

        // Drop noisy Docker BuildKit / layer pull / terraform refresh chatter on success
        let is_noise = lower.contains("pulling fs layer")
            || lower.contains("waiting")
            || lower.contains("verifying checksum")
            || lower.contains("download complete")
            || lower.contains("extracting")
            || lower.contains("already exists")
            || lower.contains("pull complete")
            || lower.starts_with("#") && (lower.contains(" cached") || lower.contains(" done"))
            || lower.contains("refreshing state...")
            || lower.contains("reading...");

        if is_noise && exit_code == 0 {
            dropped_noise += 1;
            continue;
        }

        // Collapse excessive whitespace in wide kubectl/docker/gh tables
        let compact = collapse_table_spaces(trimmed);
        kept.push(compact);
    }

    if kept.len() <= max_keep && dropped_noise == 0 {
        return kept.join("\n");
    }

    let mut out = String::new();
    if kept.len() > max_keep {
        let head_n = max_keep * 2 / 3;
        let tail_n = max_keep - head_n;
        for l in &kept[..head_n] {
            out.push_str(l);
            out.push('\n');
        }
        let omitted = kept.len() - max_keep;
        out.push_str(&format!(
            "... [{omitted} lines omitted, {dropped_noise} noise lines filtered] ...\n"
        ));
        for l in &kept[kept.len() - tail_n..] {
            out.push_str(l);
            out.push('\n');
        }
    } else {
        out.push_str(&kept.join("\n"));
        if dropped_noise > 0 {
            out.push_str(&format!("\n[{dropped_noise} progress/noise lines omitted]"));
        }
    }

    out.trim_end().to_string()
}

fn collapse_table_spaces(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut spaces = 0usize;
    for ch in line.chars() {
        if ch == ' ' {
            spaces += 1;
            if spaces <= 2 {
                out.push(' ');
            }
        } else {
            spaces = 0;
            out.push(ch);
        }
    }
    out
}
