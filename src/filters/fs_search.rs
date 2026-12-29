use crate::config::Profile;
use std::collections::BTreeMap;

/// Compresses filesystem & search output (`ls`, `dir`, `Get-ChildItem`, `tree`,
/// `rg`, `grep`, `Select-String`, `find`).
pub fn filter_fs_search(command: &str, input: &str, profile: Profile) -> String {
    if profile == Profile::Passthrough {
        return input.to_string();
    }

    let lower = command.trim().to_ascii_lowercase();
    if lower.starts_with("rg ")
        || lower.starts_with("grep ")
        || lower.starts_with("select-string")
        || lower.starts_with("sls ")
    {
        return filter_grep_output(input, profile);
    }

    let max_entries = match profile {
        Profile::Balanced => 80,
        Profile::Aggressive => 35,
        Profile::Passthrough => usize::MAX,
    };

    let lines: Vec<&str> = input
        .lines()
        .map(|l| l.trim_end())
        .filter(|l| !l.trim().is_empty())
        .collect();

    if lines.len() <= max_entries {
        return lines.join("\n");
    }

    let omitted = lines.len() - max_entries;
    let mut out: Vec<String> = lines[..max_entries].iter().map(|s| (*s).to_string()).collect();
    out.push(format!("... [{omitted} more entries omitted]"));
    out.join("\n")
}

fn filter_grep_output(input: &str, profile: Profile) -> String {
    let max_per_file = match profile {
        Profile::Balanced => 8,
        Profile::Aggressive => 3,
        Profile::Passthrough => usize::MAX,
    };

    let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut ungrouped: Vec<String> = Vec::new();

    for line in input.lines() {
        if line.trim().is_empty() {
            continue;
        }
        // Match `path:line:content` or `path:content` (avoiding Windows drive letter C:\)
        let search_from = if line.len() > 2 && line.as_bytes()[1] == b':' { 2 } else { 0 };
        if let Some(rel_colon) = line[search_from..].find(':') {
            let idx = search_from + rel_colon;
            let file = line[..idx].to_string();
            let rest = line[idx + 1..].to_string();
            grouped.entry(file).or_default().push(rest);
        } else {
            ungrouped.push(line.to_string());
        }
    }

    if grouped.is_empty() {
        return ungrouped.join("\n");
    }

    let mut out = Vec::new();
    for (file, matches) in grouped {
        out.push(format!("{file} ({} matches):", matches.len()));
        for m in matches.iter().take(max_per_file) {
            out.push(format!("  {m}"));
        }
        if matches.len() > max_per_file {
            out.push(format!("  ... (+{} more in file)", matches.len() - max_per_file));
        }
    }
    if !ungrouped.is_empty() {
        out.extend(ungrouped);
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_and_caps_rg_matches_by_file() {
        let mut lines = Vec::new();
        for i in 1..=12 {
            lines.push(format!("src/lib.rs:{i}:let x_{i} = {i};"));
        }
        let raw = lines.join("\n");
        let out = filter_fs_search("rg let src/", &raw, Profile::Balanced);
        assert!(out.contains("src/lib.rs (12 matches):"));
        assert!(out.contains("(+4 more in file)"));
    }
}
