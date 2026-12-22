use crate::filters::ansi;
use crate::opencode::ParsedOpenCodeOutput;
use serde_json::Value;
use std::path::Path;
use std::process::Command;

pub(crate) fn push_unique(target: &mut Vec<String>, value: &str) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return;
    }
    if !target.iter().any(|v| v == trimmed) {
        target.push(trimmed.to_string());
    }
}

fn json_str(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub(crate) fn truncate_for_log(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push_str("...");
    out
}

fn extract_tool_detail(input: &Value) -> (Option<String>, Option<String>) {
    let file = json_str(input, "filePath")
        .or_else(|| json_str(input, "file_path"))
        .or_else(|| json_str(input, "path"));
    let command = json_str(input, "command").or_else(|| json_str(input, "CommandLine"));
    if let Some(f) = file {
        (Some(f), None)
    } else if let Some(c) = command {
        (None, Some(c))
    } else {
        (None, None)
    }
}

pub fn parse_ndjson_events_detailed(raw: &str) -> ParsedOpenCodeOutput {
    let mut out = ParsedOpenCodeOutput::default();
    let mut any_text = String::new();
    let mut last_text: Option<String> = None;
    let mut saw_json = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.starts_with('{') {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        saw_json = true;

        if out.session_id.is_none() {
            out.session_id = val
                .get("sessionID")
                .or_else(|| val.get("sessionId"))
                .or_else(|| val.get("session_id"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
        }

        if let Some(err) = val.get("error") {
            let msg = err
                .as_str()
                .map(|s| s.to_string())
                .or_else(|| json_str(err, "message"))
                .or_else(|| json_str(err, "name"))
                .or_else(|| {
                    err.get("data")
                        .and_then(|d| d.get("message"))
                        .and_then(|m| m.as_str())
                        .map(|s| s.to_string())
                })
                .unwrap_or_else(|| truncate_for_log(&err.to_string(), 240));
            push_unique(&mut out.errors, &msg);
        }

        let event_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let part = val.get("part");
        let part_type = part
            .and_then(|p| p.get("type"))
            .and_then(|v| v.as_str())
            .unwrap_or("");

        let tool_name = val
            .get("tool")
            .and_then(|v| v.as_str())
            .or_else(|| part.and_then(|p| p.get("tool")).and_then(|v| v.as_str()))
            .map(|s| s.to_string());
        let is_tool_event = event_type == "tool_call"
            || event_type == "tool_use"
            || part_type == "tool"
            || part_type == "tool_use"
            || part_type == "tool_call"
            || tool_name.is_some();

        if is_tool_event {
            let name = tool_name.unwrap_or_else(|| "tool".to_string());
            let state = part.and_then(|p| p.get("state")).or_else(|| val.get("state"));
            let status = state
                .and_then(|s| s.get("status"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let input = state
                .and_then(|s| s.get("input"))
                .or_else(|| val.get("input"))
                .or_else(|| part.and_then(|p| p.get("input")))
                .cloned()
                .unwrap_or(Value::Null);
            let (file, command) = extract_tool_detail(&input);
            if let Some(f) = file.clone() {
                push_unique(&mut out.files_touched, &f);
            }
            if let Some(c) = command.clone() {
                push_unique(&mut out.commands_run, &c);
            }
            let target = file.or(command).unwrap_or_default();
            let mut summary = name.clone();
            if !target.is_empty() {
                summary.push_str(": ");
                summary.push_str(&truncate_for_log(&target, 160));
            }
            if !status.is_empty() {
                summary.push_str(" [");
                summary.push_str(status);
                summary.push(']');
            }
            push_unique(&mut out.tool_actions, &summary);

            if let Some(err) = state.and_then(|s| s.get("error")) {
                let msg = err
                    .as_str()
                    .map(|s| s.to_string())
                    .or_else(|| json_str(err, "message"))
                    .unwrap_or_else(|| truncate_for_log(&err.to_string(), 240));
                push_unique(&mut out.errors, &format!("{name}: {msg}"));
            } else if status == "error" {
                push_unique(&mut out.errors, &format!("{name}: tool reported error"));
            }
        }

        let is_text = event_type.contains("text") || part_type.contains("text");
        let text = part
            .and_then(|p| p.get("text"))
            .and_then(|v| v.as_str())
            .or_else(|| val.get("text").and_then(|v| v.as_str()))
            .map(|s| s.to_string());

        if let Some(t) = text {
            if !t.trim().is_empty() {
                if is_text || last_text.is_none() {
                    if !any_text.is_empty() {
                        any_text.push_str("\n\n");
                    }
                    any_text.push_str(&t);
                }
                last_text = Some(t);
            }
        }
    }

    out.text = if !any_text.trim().is_empty() {
        any_text.trim().to_string()
    } else if let Some(t) = last_text {
        t.trim().to_string()
    } else if saw_json {
        ansi::clean_terminal_noise(raw).trim().to_string()
    } else {
        ansi::clean_terminal_noise(raw).trim().to_string()
    };

    out
}

#[allow(dead_code)]
pub fn parse_ndjson_events(raw: &str) -> (Option<String>, String) {
    let parsed = parse_ndjson_events_detailed(raw);
    (parsed.session_id, parsed.text)
}

pub(crate) fn collect_git_changes(dir: &Path) -> String {
    let mut status_cmd = Command::new("git");
    status_cmd.args(["-C"]).arg(dir).args(["status", "--short"]);
    let status_lines: Vec<String> = match status_cmd.output() {
        Ok(o) if o.status.success() => {
            let raw = String::from_utf8_lossy(&o.stdout);
            raw.lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.trim_end().to_string())
                .collect()
        }
        _ => Vec::new(),
    };

    let mut diff_cmd = Command::new("git");
    diff_cmd.args(["-C"]).arg(dir).args(["diff", "--stat"]);
    let diff_lines: Vec<String> = match diff_cmd.output() {
        Ok(o) if o.status.success() => {
            let raw = String::from_utf8_lossy(&o.stdout);
            raw.lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.trim_end().to_string())
                .collect()
        }
        _ => Vec::new(),
    };

    let mut out = String::new();
    if !status_lines.is_empty() {
        let total = status_lines.len();
        let show: Vec<String> = status_lines.into_iter().take(40).collect();
        out.push_str("status:\n");
        out.push_str(&show.join("\n"));
        if total > 40 {
            out.push_str(&format!("\n... (+{} more files)", total - 40));
        }
    }

    if !diff_lines.is_empty() {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        let total = diff_lines.len();
        let show: Vec<String> = diff_lines.into_iter().take(30).collect();
        out.push_str("diff --stat:\n");
        out.push_str(&show.join("\n"));
        if total > 30 {
            out.push_str(&format!("\n... (+{} more lines)", total - 30));
        }
    }

    out
}

fn is_section_heading(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() {
        return false;
    }
    if t.starts_with('#') {
        return true;
    }
    t.starts_with("**")
        && t.ends_with("**")
        && t.chars().count() <= 120
        && t.chars().count() >= 4
}

pub fn preserve_summary_with_index(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    let total = trimmed.chars().count();
    if total <= max_chars {
        return trimmed.to_string();
    }

    let head_chars = ((max_chars as f64) * 0.45).round() as usize;
    let tail_chars = ((max_chars as f64) * 0.50).round() as usize;
    let head_chars = head_chars.max(200).min(total);
    let tail_chars = tail_chars.max(200).min(total.saturating_sub(head_chars));

    let head: String = trimmed.chars().take(head_chars).collect();
    let chars: Vec<char> = trimmed.chars().collect();
    let tail_start = chars.len().saturating_sub(tail_chars);
    let tail: String = chars[tail_start..].iter().collect();

    let middle_start = head_chars.min(chars.len());
    let middle_end = tail_start.min(chars.len());
    let middle: String = if middle_start < middle_end {
        chars[middle_start..middle_end].iter().collect()
    } else {
        String::new()
    };
    let mut sections: Vec<String> = Vec::new();
    for line in middle.lines() {
        if is_section_heading(line) {
            let clean = line
                .trim()
                .trim_start_matches('#')
                .trim()
                .trim_matches('*')
                .trim();
            if !clean.is_empty() {
                push_unique(&mut sections, &truncate_for_log(clean, 80));
            }
            if sections.len() >= 8 {
                break;
            }
        }
    }
    let omitted = total.saturating_sub(head_chars).saturating_sub(tail_chars);
    let section_index = if sections.is_empty() {
        "none".to_string()
    } else {
        sections.join(" | ")
    };

    format!(
        "{head}\n\n... [{omitted} chars omitted | sections: {section_index} | full log: ecollm raw <id>] ...\n\n{tail}"
    )
}

pub(crate) fn build_readable_cache_log(
    summary: &str,
    raw: &str,
    tool_actions: &[String],
    errors: &[String],
    changed_files: &str,
) -> String {
    let mut out = String::new();
    out.push_str("=== SUMMARY / ASSISTANT OUTPUT ===\n");
    out.push_str(summary.trim());
    out.push_str("\n\n");

    if !tool_actions.is_empty() {
        out.push_str("=== TOOL ACTIONS ===\n");
        for a in tool_actions {
            out.push_str("- ");
            out.push_str(a);
            out.push('\n');
        }
        out.push('\n');
    }

    if !errors.is_empty() {
        out.push_str("=== ERRORS ===\n");
        for e in errors {
            out.push_str("- ");
            out.push_str(e);
            out.push('\n');
        }
        out.push('\n');
    }

    if !changed_files.trim().is_empty() {
        out.push_str("=== GIT STATUS & DIFF STAT ===\n");
        out.push_str(changed_files.trim());
        out.push_str("\n\n");
    }

    out.push_str("=== RAW OUTPUT / NDJSON ===\n");
    out.push_str(raw);
    if !raw.ends_with('\n') {
        out.push('\n');
    }
    out
}

pub fn is_stale_session_error(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let mentions_session = lower.contains("session");
    let stale = lower.contains("not found")
        || lower.contains("does not exist")
        || lower.contains("no such session")
        || lower.contains("unknown session")
        || lower.contains("invalid session")
        || (lower.contains("session id")
            && (lower.contains("invalid") || lower.contains("missing")));
    mentions_session && stale
}
