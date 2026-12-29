use crate::config::Profile;
use std::collections::HashMap;

/// Compresses build & package-manager output (`cargo build/check/clippy`,
/// `npm/pnpm/yarn/bun install/build`, `pip/uv install`, `tsc`, `go build`).
///
/// Preserves all compiler/build errors intact and deduplicates repeated warnings.
pub fn filter_build(input: &str, exit_code: i32, profile: Profile) -> String {
    if profile == Profile::Passthrough {
        return input.to_string();
    }

    let mut out: Vec<String> = Vec::new();
    let mut warning_counts: HashMap<String, usize> = HashMap::new();
    let mut skipped_progress = 0usize;

    for line in input.lines() {
        let t = line.trim();

        // Strip download/fetch/progress chatter
        let is_progress = t.starts_with("Downloading ")
            || t.starts_with("Downloaded ")
            || t.starts_with("Fetching ")
            || t.starts_with("Fetch ")
            || t.starts_with("Using cached ")
            || t.starts_with("Requirement already satisfied:")
            || (t.starts_with("added ") && t.contains("packages in"))
            || t.starts_with("up to date")
            || t.starts_with("Lockfile is up to date")
            || (exit_code == 0
                && (t.starts_with("Compiling ")
                    || (profile == Profile::Aggressive
                        && (t.starts_with("Checking ")
                            || t.starts_with("Documenting ")
                            || t.starts_with("Fresh ")
                            || t.starts_with("Locking ")
                            || t.starts_with("Updating crates.io index")))));

        if is_progress {
            skipped_progress += 1;
            continue;
        }

        // Deduplicate single-line warnings like "warning: unused variable..."
        if t.starts_with("warning:") && !t.contains("generated") {
            let count = warning_counts.entry(t.to_string()).or_insert(0);
            *count += 1;
            if *count > 1 {
                continue;
            }
        }

        out.push(line.to_string());
    }

    // Annotate deduplicated warnings if any appeared > 1 time
    let dup_warnings: Vec<String> = warning_counts
        .into_iter()
        .filter(|(_, c)| *c > 1)
        .map(|(w, c)| format!("{w} (×{c})"))
        .collect();

    if !dup_warnings.is_empty() {
        out.push(format!("[ecollm: deduplicated warnings: {}]", dup_warnings.len()));
    }
    if skipped_progress > 0 && exit_code == 0 {
        out.insert(0, format!("[ecollm: {skipped_progress} build/install progress lines stripped]"));
    }

    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_errors_and_strips_compiling_on_success() {
        let raw_ok = "Downloading foo\nCompiling a\nCompiling b\nFinished `dev` profile in 2.0s";
        let out_ok = filter_build(raw_ok, 0, Profile::Balanced);
        assert!(!out_ok.contains("Compiling a"));
        assert!(out_ok.contains("Finished `dev` profile"));

        let raw_err = "Compiling a\nerror[E0425]: cannot find value `x` in this scope\n  --> src/main.rs:3:5";
        let out_err = filter_build(raw_err, 1, Profile::Balanced);
        assert!(out_err.contains("error[E0425]"));
        assert!(out_err.contains("src/main.rs:3:5"));
    }
}
