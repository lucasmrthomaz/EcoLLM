use regex::Regex;
use std::sync::OnceLock;

fn ansi_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        // Matches CSI (\x1b[...), OSC (\x1b]...BEL/ST), and simple 2-byte ESC sequences
        Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-Z\\-_]").unwrap()
    })
}

/// Strips ANSI escape sequences, resolves carriage-return (`\r`) progress
/// overwrites to their final visible state, and collapses excessive blank lines.
pub fn clean_terminal_noise(input: &str) -> String {
    let no_ansi = ansi_regex().replace_all(input, "");
    let mut out_lines: Vec<String> = Vec::new();
    let mut consecutive_blank = 0usize;

    for raw_line in no_ansi.split('\n') {
        // Resolve \r overwrites (progress bars, spinners): keep the last non-empty segment,
        // or empty if the line ended cleanly with \r\n.
        let line = if raw_line.contains('\r') {
            let trimmed_cr = raw_line.trim_end_matches('\r');
            if let Some(pos) = trimmed_cr.rfind('\r') {
                &trimmed_cr[pos + 1..]
            } else {
                trimmed_cr
            }
        } else {
            raw_line
        };

        let trimmed_end = line.trim_end();
        if trimmed_end.is_empty() {
            consecutive_blank += 1;
            if consecutive_blank <= 1 {
                out_lines.push(String::new());
            }
        } else {
            consecutive_blank = 0;
            out_lines.push(trimmed_end.to_string());
        }
    }

    // Trim trailing blank lines
    while out_lines.last().is_some_and(|l| l.is_empty()) {
        out_lines.pop();
    }

    out_lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_ansi_and_progress_overwrites() {
        let raw = "\x1b[32mDownloading\x1b[0m 10%\rDownloading 50%\rDownloading 100%\n\n\n\nDone!\n";
        let cleaned = clean_terminal_noise(raw);
        assert_eq!(cleaned, "Downloading 100%\n\nDone!");
    }
}
