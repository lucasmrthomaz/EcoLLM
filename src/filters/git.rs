use crate::config::Profile;
use regex::Regex;
use std::sync::OnceLock;

pub fn filter_git(command: &str, input: &str, exit_code: i32, profile: Profile) -> String {
    let lower = command.trim().to_ascii_lowercase();
    if exit_code != 0 {
        // Keep errors intact; only strip hint noise
        return strip_git_hints(input);
    }

    if lower.starts_with("git status") {
        filter_git_status(input)
    } else if lower.starts_with("git diff") {
        filter_git_diff(input, profile)
    } else if lower.starts_with("git log") {
        filter_git_log(input, profile)
    } else if lower.starts_with("git push")
        || lower.starts_with("git pull")
        || lower.starts_with("git fetch")
    {
        filter_git_transfer(input)
    } else {
        strip_git_hints(input)
    }
}

fn strip_git_hints(input: &str) -> String {
    input
        .lines()
        .filter(|l| !l.trim_start().starts_with("hint: ") && !l.trim_start().starts_with("(use \"git "))
        .collect::<Vec<_>>()
        .join("\n")
}

fn filter_git_status(input: &str) -> String {
    // If already porcelain/short, return as-is
    if input.lines().all(|l| {
        l.starts_with("##")
            || (l.len() >= 3 && matches!(l.as_bytes()[2], b' ') && !l.starts_with("On "))
            || l.trim().is_empty()
    }) {
        return input.to_string();
    }

    let mut branch = String::new();
    let mut staged = Vec::new();
    let mut unstaged = Vec::new();
    let mut untracked = Vec::new();

    #[derive(Copy, Clone, PartialEq)]
    enum Section {
        None,
        Staged,
        Unstaged,
        Untracked,
    }
    let mut section = Section::None;

    for line in input.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("(use \"git ") || t.starts_with("no changes added") {
            continue;
        }
        if t.starts_with("On branch ") || t.starts_with("HEAD detached") {
            branch = t.to_string();
            continue;
        }
        if t.starts_with("Your branch is ") {
            if branch.is_empty() {
                branch = t.to_string();
            } else {
                branch.push_str(&format!(" ({t})"));
            }
            continue;
        }
        if t.starts_with("Changes to be committed:") {
            section = Section::Staged;
            continue;
        }
        if t.starts_with("Changes not staged for commit:") || t.starts_with("Unmerged paths:") {
            section = Section::Unstaged;
            continue;
        }
        if t.starts_with("Untracked files:") {
            section = Section::Untracked;
            continue;
        }
        if t.starts_with("nothing to commit") {
            if !branch.is_empty() {
                return format!("{branch}\nclean");
            }
            return "clean".to_string();
        }

        match section {
            Section::Staged => staged.push(t.to_string()),
            Section::Unstaged => unstaged.push(t.to_string()),
            Section::Untracked => untracked.push(t.to_string()),
            Section::None => {}
        }
    }

    if branch.is_empty() && staged.is_empty() && unstaged.is_empty() && untracked.is_empty() {
        return strip_git_hints(input);
    }

    let mut out = Vec::new();
    if !branch.is_empty() {
        out.push(branch);
    }
    if !staged.is_empty() {
        out.push(format!("Staged ({}): {}", staged.len(), staged.join(", ")));
    }
    if !unstaged.is_empty() {
        out.push(format!("Modified ({}): {}", unstaged.len(), unstaged.join(", ")));
    }
    if !untracked.is_empty() {
        out.push(format!("Untracked ({}): {}", untracked.len(), untracked.join(", ")));
    }
    out.join("\n")
}

fn filter_git_diff(input: &str, profile: Profile) -> String {
    let max_file_lines = match profile {
        Profile::Balanced => 150,
        Profile::Aggressive => 60,
        Profile::Passthrough => return input.to_string(),
    };

    let mut out = Vec::new();
    let mut current_file_lines = 0usize;
    let mut truncated_in_file = 0usize;

    for line in input.lines() {
        if line.starts_with("diff --git ") {
            if truncated_in_file > 0 {
                out.push(format!("... [{truncated_in_file} diff lines truncated in file]"));
            }
            current_file_lines = 0;
            truncated_in_file = 0;
            out.push(line.to_string());
            continue;
        }

        current_file_lines += 1;
        if current_file_lines <= max_file_lines
            || line.starts_with("@@ ")
            || line.starts_with("--- ")
            || line.starts_with("+++ ")
        {
            if truncated_in_file > 0 && line.starts_with("@@ ") {
                out.push(format!("... [{truncated_in_file} diff lines truncated]"));
                truncated_in_file = 0;
            }
            out.push(line.to_string());
        } else {
            truncated_in_file += 1;
        }
    }

    if truncated_in_file > 0 {
        out.push(format!("... [{truncated_in_file} diff lines truncated in file]"));
    }
    out.join("\n")
}

fn commit_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^commit ([0-9a-f]{7,40})(.*)$").unwrap())
}

fn filter_git_log(input: &str, profile: Profile) -> String {
    // If already oneline-like (no "commit <hash>" headers), keep compact
    if !input.lines().any(|l| commit_re().is_match(l)) {
        return input.to_string();
    }

    let max_commits = match profile {
        Profile::Balanced => 30,
        Profile::Aggressive => 15,
        Profile::Passthrough => return input.to_string(),
    };

    let mut commits = Vec::new();
    let mut hash = String::new();
    let mut author = String::new();
    let mut date = String::new();
    let mut subject = String::new();

    let flush = |commits: &mut Vec<String>,
                 hash: &mut String,
                 author: &mut String,
                 date: &mut String,
                 subject: &mut String| {
        if !hash.is_empty() {
            let short = &hash[..hash.len().min(7)];
            let subj = if subject.is_empty() { "(no subject)" } else { subject.as_str() };
            if date.is_empty() && author.is_empty() {
                commits.push(format!("{short} {subj}"));
            } else {
                commits.push(format!("{short} [{date}] {author}: {subj}"));
            }
            hash.clear();
            author.clear();
            date.clear();
            subject.clear();
        }
    };

    for line in input.lines() {
        if let Some(caps) = commit_re().captures(line) {
            flush(&mut commits, &mut hash, &mut author, &mut date, &mut subject);
            hash = caps[1].to_string();
        } else if let Some(rest) = line.strip_prefix("Author:") {
            author = rest.split('<').next().unwrap_or(rest).trim().to_string();
        } else if let Some(rest) = line.strip_prefix("Date:") {
            date = rest.trim().chars().take(16).collect();
        } else if subject.is_empty() && !line.trim().is_empty() && !line.starts_with("Merge:") {
            subject = line.trim().to_string();
        }
    }
    flush(&mut commits, &mut hash, &mut author, &mut date, &mut subject);

    let total = commits.len();
    if total > max_commits {
        commits.truncate(max_commits);
        commits.push(format!("... [{} more commits omitted]", total - max_commits));
    }
    commits.join("\n")
}

fn filter_git_transfer(input: &str) -> String {
    let mut out = Vec::new();
    for line in input.lines() {
        let t = line.trim();
        if t.starts_with("Enumerating objects:")
            || t.starts_with("Counting objects:")
            || t.starts_with("Compressing objects:")
            || t.starts_with("Writing objects:")
            || t.starts_with("Receiving objects:")
            || t.starts_with("Resolving deltas:")
            || t.starts_with("remote: Counting")
            || t.starts_with("remote: Compressing")
            || t.starts_with("remote: Total")
        {
            continue;
        }
        out.push(line.to_string());
    }
    if out.is_empty() {
        "ok".to_string()
    } else {
        out.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compacts_verbose_git_status() {
        let raw = "\
On branch main
Your branch is up to date with 'origin/main'.

Changes to be committed:
  (use \"git restore --staged <file>...\" to unstage)
\tmodified:   src/main.rs

Untracked files:
  (use \"git add <file>...\" to include in what will be committed)
\tnotes.txt
";
        let out = filter_git("git status", raw, 0, Profile::Balanced);
        assert!(out.contains("Staged (1): modified:   src/main.rs"));
        assert!(out.contains("Untracked (1): notes.txt"));
        assert!(!out.contains("use \"git"));
    }

    #[test]
    fn compacts_git_log() {
        let raw = "\
commit abcdef1234567890
Author: Dev <dev@example.com>
Date:   Mon Dec 10 12:00:00 2026 -0300

    feat: add token estimator

    Long body line
";
        let out = filter_git("git log", raw, 0, Profile::Balanced);
        assert_eq!(out, "abcdef1 [Mon Dec 10 12:00] Dev: feat: add token estimator");
    }
}
