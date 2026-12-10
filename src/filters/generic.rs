use crate::config::Profile;

/// Deduplicates consecutive identical lines and applies head+tail budget truncation.
pub fn filter_generic(input: &str, exit_code: i32, profile: Profile) -> String {
    let deduped = dedup_consecutive_lines(input);
    ensure_budget(&deduped, exit_code, profile)
}

pub fn dedup_consecutive_lines(input: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut prev: Option<&str> = None;
    let mut repeat_count: usize = 0;

    for line in input.lines() {
        if prev == Some(line) && !line.trim().is_empty() {
            repeat_count += 1;
        } else {
            if repeat_count > 0 {
                out.push(format!("... (repeated {repeat_count} more times)"));
                repeat_count = 0;
            }
            out.push(line.to_string());
            prev = Some(line);
        }
    }
    if repeat_count > 0 {
        out.push(format!("... (repeated {repeat_count} more times)"));
    }
    out.join("\n")
}

pub fn ensure_budget(input: &str, exit_code: i32, profile: Profile) -> String {
    let max_lines = match (profile, exit_code == 0) {
        (Profile::Passthrough, _) => return input.to_string(),
        (Profile::Balanced, true) => 120,
        (Profile::Balanced, false) => 240,
        (Profile::Aggressive, true) => 50,
        (Profile::Aggressive, false) => 120,
    };

    let lines: Vec<&str> = input.lines().collect();
    if lines.len() <= max_lines {
        return input.to_string();
    }

    let head = max_lines / 3;
    let tail = max_lines - head;
    let omitted = lines.len() - head - tail;

    let mut out = Vec::with_capacity(head + tail + 1);
    out.extend(lines[..head].iter().copied());
    let marker = format!("... [{omitted} lines omitted] ...");
    out.push(&marker);
    out.extend(lines[lines.len() - tail..].iter().copied());
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedups_consecutive_lines() {
        let input = "tick\ntick\ntick\ntick\ndone";
        let out = dedup_consecutive_lines(input);
        assert_eq!(out, "tick\n... (repeated 3 more times)\ndone");
    }

    #[test]
    fn truncates_respecting_error_budget() {
        let lines: Vec<String> = (1..=300).map(|i| format!("line {i}")).collect();
        let big = lines.join("\n");
        let ok_out = ensure_budget(&big, 0, Profile::Balanced);
        let err_out = ensure_budget(&big, 1, Profile::Balanced);
        assert!(ok_out.lines().count() < err_out.lines().count());
        assert!(ok_out.contains("lines omitted"));
    }
}
