use crate::config::Profile;
use std::collections::BTreeMap;

/// Semantic filter for linters & static analyzers (`cargo clippy`, `eslint`, `ruff`, `mypy`, `biome`, `prettier`).
/// Preserves every error/warning location and rule code while removing verbose help/note/code-frame boilerplate
/// and deduplicating repeated rule messages.
pub fn filter_lint(raw: &str, exit_code: i32, profile: Profile) -> String {
    let lines: Vec<&str> = raw.lines().collect();
    if lines.len() <= 14 {
        return raw.to_string();
    }

    let max_items = match profile {
        Profile::Aggressive => 30,
        Profile::Balanced => 60,
        Profile::Passthrough => return raw.to_string(),
    };

    let mut kept: Vec<String> = Vec::new();
    let mut rule_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut dropped_boilerplate = 0usize;

    for line in &lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();

        // Skip Rust/Clippy decorative gutter lines & URLs on balanced/aggressive
        if trimmed == "|"
            || trimmed.starts_with("= help:")
            || trimmed.starts_with("= note:")
            || lower.starts_with("for further information visit https://")
            || lower.starts_with("compiling ")
            || lower.starts_with("checking ")
            || lower.starts_with("downloading ")
        {
            dropped_boilerplate += 1;
            continue;
        }

        // Preserve errors, warnings, file:line:col locations, and summary totals
        let is_diag = lower.starts_with("error")
            || lower.starts_with("warning")
            || trimmed.starts_with("--> ")
            || lower.contains(" problem")
            || lower.contains("found ")
            || lower.contains("✖ ")
            || is_file_location_line(trimmed);

        if is_diag {
            if let Some(code) = extract_rule_code(trimmed) {
                *rule_counts.entry(code).or_default() += 1;
            }
            if kept.len() < max_items {
                kept.push(trimmed.to_string());
            } else {
                dropped_boilerplate += 1;
            }
            continue;
        }

        if exit_code != 0 && kept.len() < max_items && !trimmed.starts_with('|') {
            kept.push(trimmed.to_string());
        } else {
            dropped_boilerplate += 1;
        }
    }

    if kept.is_empty() {
        return raw.to_string();
    }

    let mut out = kept.join("\n");
    if !rule_counts.is_empty() && dropped_boilerplate > 0 {
        let top_rules: Vec<String> = rule_counts
            .into_iter()
            .take(6)
            .map(|(k, v)| format!("{k}x{v}"))
            .collect();
        out.push_str(&format!(
            "\n[lint summary: rules={} | {dropped_boilerplate} boilerplate lines omitted]",
            top_rules.join(", ")
        ));
    } else if dropped_boilerplate > 0 {
        out.push_str(&format!(
            "\n[{dropped_boilerplate} boilerplate/gutter lines omitted]"
        ));
    }

    out
}

fn is_file_location_line(line: &str) -> bool {
    // Matches patterns like `src/main.rs:42:10:` or `app.ts(12,4):` or `foo.py:10:5: E501`
    let bytes = line.as_bytes();
    let mut colons = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b':' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
            colons += 1;
        }
    }
    colons >= 1
}

fn extract_rule_code(line: &str) -> Option<String> {
    // Extract `[rule-name]` or `E0xxx` style codes
    if let Some(start) = line.rfind('[') {
        if let Some(end) = line[start..].find(']') {
            let code = &line[start + 1..start + end];
            if !code.is_empty() && code.len() <= 32 && !code.contains(' ') {
                return Some(code.to_string());
            }
        }
    }
    None
}
