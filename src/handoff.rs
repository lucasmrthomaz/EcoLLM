use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HandoffEntry {
    pub timestamp: String,
    pub session_id: Option<String>,
    pub task_summary: String,
    pub decisions: Vec<String>,
    pub constraints: Vec<String>,
    pub files_touched: Vec<String>,
    pub commands_run: Vec<String>,
    pub errors: Vec<String>,
    pub outcome_summary: String,
    pub ok: bool,
    pub raw_cache_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WorkspaceHandoff {
    pub workspace_path: String,
    pub last_session_id: Option<String>,
    pub pinned_constraints: Vec<String>,
    pub entries: Vec<HandoffEntry>,
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn canonical_workspace(work_dir: &Path) -> PathBuf {
    fs::canonicalize(work_dir).unwrap_or_else(|_| work_dir.to_path_buf())
}

pub fn workspace_hash(work_dir: &Path) -> String {
    let canonical = canonical_workspace(work_dir);
    let key = canonical.to_string_lossy();
    format!("{:016x}", fnv1a_64(key.as_bytes()))
}

fn handoff_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("handoff")
}

fn handoff_path(data_dir: &Path, work_dir: &Path) -> PathBuf {
    handoff_dir(data_dir).join(format!("{}.json", workspace_hash(work_dir)))
}

pub fn load_handoff(data_dir: &Path, work_dir: &Path) -> WorkspaceHandoff {
    let path = handoff_path(data_dir, work_dir);
    let mut handoff = fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<WorkspaceHandoff>(&raw).ok())
        .unwrap_or_default();
    if handoff.workspace_path.is_empty() {
        handoff.workspace_path = canonical_workspace(work_dir).to_string_lossy().to_string();
    }
    handoff
}

fn save_handoff(data_dir: &Path, work_dir: &Path, handoff: &WorkspaceHandoff) -> io::Result<()> {
    let dir = handoff_dir(data_dir);
    fs::create_dir_all(&dir)?;
    let path = handoff_path(data_dir, work_dir);
    let json = serde_json::to_string_pretty(handoff)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    fs::write(path, json)
}

fn push_unique_capped(target: &mut Vec<String>, value: &str, cap: usize) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return;
    }
    if target.iter().any(|existing| existing == trimmed) {
        return;
    }
    if target.len() < cap {
        target.push(trimmed.to_string());
    }
}

pub fn record_handoff(
    data_dir: &Path,
    work_dir: &Path,
    entry: HandoffEntry,
    max_entries: usize,
    new_constraints: &[String],
) {
    let mut handoff = load_handoff(data_dir, work_dir);
    handoff.workspace_path = canonical_workspace(work_dir).to_string_lossy().to_string();
    if entry.session_id.is_some() {
        handoff.last_session_id = entry.session_id.clone();
    }

    handoff.entries.push(entry);

    let keep = max_entries.max(1);
    if handoff.entries.len() > keep {
        let drop_n = handoff.entries.len() - keep;
        handoff.entries.drain(0..drop_n);
    }

    for c in new_constraints {
        push_unique_capped(&mut handoff.pinned_constraints, c, 12);
    }

    let _ = save_handoff(data_dir, work_dir, &handoff);
}

#[allow(dead_code)]
pub fn clear_handoff(data_dir: &Path, work_dir: &Path) -> io::Result<bool> {
    let path = handoff_path(data_dir, work_dir);
    if path.exists() {
        fs::remove_file(path)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max_chars).collect();
    out.push_str("...");
    out
}

fn non_empty(items: &[String]) -> Vec<String> {
    items
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect()
}

pub fn render_prompt_with_handoff(
    task: &str,
    context: Option<&str>,
    constraints: &[String],
    expected_outputs: &[String],
    handoff: &WorkspaceHandoff,
    inject_history: bool,
) -> String {
    let context = context.map(str::trim).filter(|s| !s.is_empty());
    let constraints = non_empty(constraints);
    let expected_outputs = non_empty(expected_outputs);
    let recent: Vec<&HandoffEntry> = if inject_history {
        let len = handoff.entries.len();
        let start = len.saturating_sub(4);
        handoff.entries[start..].iter().collect()
    } else {
        Vec::new()
    };

    let mut merged_constraints: Vec<String> = Vec::new();
    for c in &handoff.pinned_constraints {
        push_unique_capped(&mut merged_constraints, c, 24);
    }
    for c in &constraints {
        push_unique_capped(&mut merged_constraints, c, 24);
    }

    let has_block = !recent.is_empty()
        || !merged_constraints.is_empty()
        || context.is_some()
        || !expected_outputs.is_empty();
    if !has_block {
        return task.to_string();
    }

    let mut out = String::new();
    out.push_str("<ecollm_handoff>\n");
    out.push_str("You are continuing work in the same workspace. Reuse this shared context; do not repeat completed work.\n");

    if !recent.is_empty() {
        out.push_str("\nRecent workspace turns (most recent last):\n");
        for (i, entry) in recent.iter().enumerate() {
            let status = if entry.ok { "ok" } else { "error" };
            out.push_str(&format!(
                "{}. [{}] {}\n",
                i + 1,
                status,
                truncate_chars(&entry.task_summary, 180)
            ));
            if !entry.files_touched.is_empty() {
                out.push_str(&format!(
                    "   files: {}\n",
                    truncate_chars(&entry.files_touched.join(", "), 260)
                ));
            }
            if !entry.errors.is_empty() {
                out.push_str(&format!(
                    "   errors: {}\n",
                    truncate_chars(&entry.errors.join(" | "), 260)
                ));
            }
            if !entry.outcome_summary.trim().is_empty() {
                out.push_str(&format!(
                    "   outcome: {}\n",
                    truncate_chars(&entry.outcome_summary, 300)
                ));
            }
        }
    }

    if !merged_constraints.is_empty() {
        out.push_str("\nActive constraints:\n");
        for c in &merged_constraints {
            out.push_str(&format!("- {}\n", truncate_chars(c, 220)));
        }
    }

    if let Some(ctx) = context {
        out.push_str("\nContext from Antigravity:\n");
        out.push_str(&truncate_chars(ctx, 4000));
        out.push('\n');
    }

    if !expected_outputs.is_empty() {
        out.push_str("\nExpected outputs:\n");
        for e in &expected_outputs {
            out.push_str(&format!("- {}\n", truncate_chars(e, 220)));
        }
    }

    out.push_str("</ecollm_handoff>\n\n<task>\n");
    out.push_str(task.trim());
    out.push_str("\n</task>");
    out
}



#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("ecollm_handoff_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_entry(n: usize) -> HandoffEntry {
        HandoffEntry {
            timestamp: format!("2026-12-11T00:00:{:02}Z", n),
            session_id: Some(format!("ses_{n}")),
            task_summary: format!("task {n}"),
            decisions: vec![format!("decision {n}")],
            constraints: vec![format!("constraint {n}")],
            files_touched: vec![format!("src/file{n}.rs")],
            commands_run: vec!["cargo test".to_string()],
            errors: if n.is_multiple_of(2) { vec!["E0425".to_string()] } else { vec![] },
            outcome_summary: format!("outcome {n}"),
            ok: !n.is_multiple_of(2),
            raw_cache_id: Some(format!("deadbeef{n}")),
        }
    }

    #[test]
    fn record_handoff_prunes_and_dedupes_constraints() {
        let base = temp_dir("prune");
        let data_dir = base.join("data");
        let work_dir = base.join("ws");
        fs::create_dir_all(&work_dir).unwrap();

        for n in 1..=10 {
            record_handoff(
                &data_dir,
                &work_dir,
                sample_entry(n),
                8,
                &[format!("constraint {n}"), "shared".to_string(), "shared".to_string()],
            );
        }

        let handoff = load_handoff(&data_dir, &work_dir);
        assert_eq!(handoff.entries.len(), 8);
        assert_eq!(handoff.entries.first().unwrap().task_summary, "task 3");
        assert_eq!(handoff.entries.last().unwrap().task_summary, "task 10");
        assert_eq!(handoff.last_session_id.as_deref(), Some("ses_10"));
        assert!(handoff.pinned_constraints.iter().any(|c| c == "shared"));
        assert_eq!(
            handoff
                .pinned_constraints
                .iter()
                .filter(|c| c.as_str() == "shared")
                .count(),
            1
        );
        // capped at 12 (shared + constraint 1..11 => 12 unique; constraint 12 would exceed cap)
        assert!(handoff.pinned_constraints.len() <= 12);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn render_prompt_with_handoff_includes_context_and_history() {
        let mut handoff = WorkspaceHandoff {
            workspace_path: "/tmp/ws".to_string(),
            last_session_id: Some("ses_prev".to_string()),
            pinned_constraints: vec!["keep API stable".to_string()],
            entries: vec![sample_entry(1), sample_entry(2)],
        };
        handoff.entries[1].outcome_summary = "fixed compile error in parser".to_string();
        handoff.entries[1].files_touched = vec!["src/parser.rs".to_string()];

        let rendered = render_prompt_with_handoff(
            "Implement the new flag",
            Some("Use the existing CLI style"),
            &["no breaking changes".to_string(), "keep API stable".to_string()],
            &["cargo test passes".to_string()],
            &handoff,
            true,
        );

        assert!(rendered.contains("<ecollm_handoff>"));
        assert!(rendered.contains("Recent workspace turns"));
        assert!(rendered.contains("task 1"));
        assert!(rendered.contains("task 2"));
        assert!(rendered.contains("fixed compile error in parser"));
        assert!(rendered.contains("src/parser.rs"));
        assert!(rendered.contains("keep API stable"));
        assert!(rendered.contains("no breaking changes"));
        assert!(rendered.contains("Use the existing CLI style"));
        assert!(rendered.contains("cargo test passes"));
        assert!(rendered.contains("<task>\nImplement the new flag\n</task>"));
        // deduped
        assert_eq!(rendered.matches("keep API stable").count(), 1);
    }

    #[test]
    fn render_prompt_passthrough_when_empty() {
        let handoff = WorkspaceHandoff::default();
        let rendered = render_prompt_with_handoff("just do it", None, &[], &[], &handoff, true);
        assert_eq!(rendered, "just do it");
    }

    #[test]
    fn clear_handoff_removes_file() {
        let base = temp_dir("clear");
        let data_dir = base.join("data");
        let work_dir = base.join("ws");
        fs::create_dir_all(&work_dir).unwrap();

        record_handoff(&data_dir, &work_dir, sample_entry(1), 8, &[]);
        let path = handoff_path(&data_dir, &work_dir);
        assert!(path.exists());

        let removed = clear_handoff(&data_dir, &work_dir).unwrap();
        assert!(removed);
        assert!(!path.exists());
        let removed_again = clear_handoff(&data_dir, &work_dir).unwrap();
        assert!(!removed_again);

        let _ = fs::remove_dir_all(&base);
    }
}
