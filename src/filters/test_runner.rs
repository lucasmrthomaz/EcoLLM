use crate::config::Profile;

/// Compresses test runner output (`cargo test`, `pytest`, `jest`, `vitest`,
/// `go test`, `dotnet test`).
///
/// Safety invariant: when `exit_code != 0`, ALL failing test details,
/// assertion diffs, and stacktraces are preserved verbatim; only passing noise
/// is collapsed.
pub fn filter_test(input: &str, exit_code: i32, profile: Profile) -> String {
    if profile == Profile::Passthrough {
        return input.to_string();
    }

    let lines: Vec<&str> = input.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut passed_collapsed = 0usize;

    for line in &lines {
        let trimmed = line.trim();

        // Collapse individual passing test lines
        let is_passing_line = (trimmed.starts_with("test ") && trimmed.ends_with("... ok"))
            || trimmed.starts_with("PASS ")
            || (trimmed.starts_with("✓ ") && !trimmed.contains("FAIL"))
            || (trimmed.starts_with("--- PASS:") && exit_code == 0)
            || (trimmed.starts_with("ok  \t") && exit_code == 0);

        // Collapse compilation chatter when tests pass
        let is_compile_chatter = exit_code == 0
            && (trimmed.starts_with("Compiling ")
                || trimmed.starts_with("Checking ")
                || trimmed.starts_with("Downloading ")
                || trimmed.starts_with("Downloaded "));

        if is_passing_line || is_compile_chatter {
            if is_passing_line {
                passed_collapsed += 1;
            }
            continue;
        }

        // Skip empty "running N tests" boilerplate only when collapsing passed lines on success
        if exit_code == 0 && trimmed.starts_with("Doc-tests ") {
            out.push(line.to_string());
            continue;
        }

        out.push(line.to_string());
    }

    if passed_collapsed > 0 {
        let note = format!("[ecollm: {passed_collapsed} passing test lines collapsed]");
        out.insert(0, note);
    }

    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapses_passing_tests_on_success() {
        let raw = "\
Compiling ecollm v0.1.0
    Finished test target(s) in 1.2s
running 3 tests
test a::t1 ... ok
test a::t2 ... ok
test a::t3 ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
";
        let out = filter_test(raw, 0, Profile::Balanced);
        assert!(out.contains("3 passing test lines collapsed"));
        assert!(out.contains("test result: ok. 3 passed"));
        assert!(!out.contains("test a::t1 ... ok"));
    }

    #[test]
    fn preserves_failures_and_panics_on_nonzero_exit() {
        let raw = "\
running 2 tests
test a::t1 ... ok
test a::t2 ... FAILED

failures:

---- a::t2 stdout ----
thread 'a::t2' panicked at src/lib.rs:42:5:
assertion `left == right` failed
  left: 1
 right: 2

test result: FAILED. 1 passed; 1 failed
";
        let out = filter_test(raw, 1, Profile::Balanced);
        assert!(out.contains("1 passing test lines collapsed"));
        assert!(out.contains("test a::t2 ... FAILED"));
        assert!(out.contains("assertion `left == right` failed"));
        assert!(out.contains("left: 1"));
    }
}
