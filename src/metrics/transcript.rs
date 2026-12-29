use crate::tokens;
use chrono::{DateTime, Duration, Local, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AgyModelUsage {
    pub id: String,
    pub steps: usize,
    pub input_tokens: usize,
    pub output_tokens: usize,
    pub cache_read_tokens: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TranscriptEvent {
    pub ts: String,
    pub model: Option<String>,
    pub input_tokens: usize,
    pub output_tokens: usize,
    pub cache_read_tokens: usize,
    /// True when parsed directly from PLANNER_RESPONSE token fields (exact telemetry).
    pub exact: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct CachedConversation {
    offset: u64,
    has_exact: bool,
    #[serde(default)]
    skipped_corrupted_lines: usize,
    events: Vec<TranscriptEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct TranscriptCache {
    version: u32,
    conversations: HashMap<String, CachedConversation>,
}

#[derive(Debug, Clone, Default)]
pub struct TranscriptWindowSummary {
    pub today_conversations: usize,
    pub today_active_tokens: usize,
    pub window_conversations: usize,
    pub window_active_tokens: usize,
    pub window_input_tokens: usize,
    pub window_output_tokens: usize,
    pub window_cache_read_tokens: usize,
    pub window_steps: usize,
    pub window_models: Vec<AgyModelUsage>,
    pub window_first_event: Option<DateTime<Utc>>,
    pub exact_telemetry: bool,
    pub window_events: Vec<(DateTime<Utc>, usize)>,
    pub skipped_corrupted_lines: usize,
}

const CACHE_VERSION: u32 = 1;

fn transcript_cache_path(data_dir: &Path) -> PathBuf {
    data_dir.join("transcript_cache.json")
}

fn load_cache(data_dir: &Path) -> TranscriptCache {
    let path = transcript_cache_path(data_dir);
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<TranscriptCache>(&s).ok())
        .filter(|c| c.version == CACHE_VERSION)
        .unwrap_or_else(|| TranscriptCache {
            version: CACHE_VERSION,
            conversations: HashMap::new(),
        })
}

fn save_cache(data_dir: &Path, cache: &TranscriptCache) {
    if fs::create_dir_all(data_dir).is_ok() {
        if let Ok(json) = serde_json::to_string(cache) {
            let _ = fs::write(transcript_cache_path(data_dir), json);
        }
    }
}

/// Returns all existing Antigravity brain directories across App 2.0, IDE, and CLI.
/// When `ECOLLM_AGY_BRAIN_DIR` is set, returns only that directory (useful for tests/CI).
pub(crate) fn antigravity_brain_dirs() -> Vec<PathBuf> {
    if let Ok(dir) = std::env::var("ECOLLM_AGY_BRAIN_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return vec![PathBuf::from(trimmed)];
        }
    }

    #[cfg(windows)]
    let home = std::env::var("USERPROFILE").ok().map(PathBuf::from);
    #[cfg(not(windows))]
    let home = std::env::var("HOME").ok().map(PathBuf::from);

    let Some(base) = home else {
        return Vec::new();
    };
    let gemini = base.join(".gemini");
    let candidates = [
        gemini.join("antigravity").join("brain"),
        gemini.join("antigravity-ide").join("brain"),
        gemini.join("antigravity-cli").join("brain"),
    ];
    let existing: Vec<PathBuf> = candidates.into_iter().filter(|p| p.is_dir()).collect();
    if existing.is_empty() {
        vec![gemini.join("antigravity").join("brain")]
    } else {
        existing
    }
}

pub(crate) fn antigravity_brain_dir() -> Option<PathBuf> {
    antigravity_brain_dirs().into_iter().next()
}

fn parse_line_event(line: &str) -> Option<TranscriptEvent> {
    let v: Value = serde_json::from_str(line).ok()?;
    let ts = v
        .get("created_at")
        .or_else(|| v.get("timestamp"))
        .and_then(|x| x.as_str())?
        .to_string();

    let input_tok = v.get("input_tokens").and_then(|x| x.as_u64());
    let output_tok = v.get("output_tokens").and_then(|x| x.as_u64());
    let cache_tok = v
        .get("cache_read_tokens")
        .and_then(|x| x.as_u64())
        .unwrap_or(0);

    if input_tok.is_some() || output_tok.is_some() {
        let model = v
            .get("model")
            .and_then(|x| x.as_str())
            .map(|s| s.to_string());
        return Some(TranscriptEvent {
            ts,
            model,
            input_tokens: input_tok.unwrap_or(0) as usize,
            output_tokens: output_tok.unwrap_or(0) as usize,
            cache_read_tokens: cache_tok as usize,
            exact: true,
        });
    }

    // Fallback for non-PLANNER_RESPONSE / legacy transcripts: estimate content payload only
    let content = v.get("content").and_then(|x| x.as_str()).unwrap_or("");
    if content.trim().is_empty() {
        return None;
    }
    let est = tokens::estimate_tokens(content);
    Some(TranscriptEvent {
        ts,
        model: None,
        input_tokens: 0,
        output_tokens: est,
        cache_read_tokens: 0,
        exact: false,
    })
}

fn update_cached_conversation(
    transcript_path: &Path,
    cached: &mut CachedConversation,
    file_len: u64,
    prune_before: DateTime<Utc>,
) -> bool {
    let mut dirty = false;
    if file_len < cached.offset {
        cached.offset = 0;
        cached.has_exact = false;
        cached.skipped_corrupted_lines = 0;
        cached.events.clear();
        dirty = true;
    }

    if file_len > cached.offset {
        if let Ok(mut file) = File::open(transcript_path) {
            if file.seek(SeekFrom::Start(cached.offset)).is_ok() {
                let mut reader = BufReader::new(file);
                let mut buf: Vec<u8> = Vec::new();
                let mut pos = cached.offset;
                loop {
                    buf.clear();
                    let Ok(bytes_read) = reader.read_until(b'\n', &mut buf) else {
                        break;
                    };
                    if bytes_read == 0 {
                        break;
                    }
                    let ended_newline = buf.ends_with(b"\n");
                    let line_cow = String::from_utf8_lossy(&buf);
                    let trimmed = line_cow.trim();
                    if !trimmed.is_empty() {
                        if let Some(ev) = parse_line_event(trimmed) {
                            if ev.exact {
                                cached.has_exact = true;
                            }
                            cached.events.push(ev);
                            pos += bytes_read as u64;
                            dirty = true;
                        } else if ended_newline {
                            // Complete line that did not yield a token event:
                            // count as corrupted only if JSON parsing itself fails.
                            if serde_json::from_str::<Value>(trimmed).is_err() {
                                cached.skipped_corrupted_lines += 1;
                            }
                            pos += bytes_read as u64;
                            dirty = true;
                        } else {
                            // Partial trailing line currently being written: stop and retry next poll
                            break;
                        }
                    } else if ended_newline {
                        pos += bytes_read as u64;
                        dirty = true;
                    } else {
                        break;
                    }
                }
                cached.offset = pos;
            }
        }
    }

    // Prune old events beyond retention horizon so cache stays lean
    let before_len = cached.events.len();
    cached.events.retain(|ev| {
        DateTime::parse_from_rfc3339(&ev.ts)
            .map(|dt| dt.with_timezone(&Utc) >= prune_before)
            .unwrap_or(false)
    });
    if cached.events.len() != before_len {
        dirty = true;
    }

    dirty
}

#[allow(dead_code)]
pub fn scan_brain_dir_window(
    brain_dir: &Path,
    data_dir: &Path,
    window_hours: u64,
    now: DateTime<Utc>,
) -> TranscriptWindowSummary {
    scan_brain_dir_window_since(brain_dir, data_dir, window_hours, None, now)
}

pub fn scan_brain_dir_window_since(
    brain_dir: &Path,
    data_dir: &Path,
    window_hours: u64,
    window_start_override: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> TranscriptWindowSummary {
    scan_brain_dir_window_since_with_options(
        brain_dir,
        data_dir,
        window_hours,
        window_start_override,
        now,
        false,
    )
}

pub fn scan_brain_dir_window_since_with_options(
    brain_dir: &Path,
    data_dir: &Path,
    window_hours: u64,
    window_start_override: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
    read_only: bool,
) -> TranscriptWindowSummary {
    let Ok(entries) = fs::read_dir(brain_dir) else {
        return TranscriptWindowSummary::default();
    };

    let today_local = Local::now().date_naive();
    let window_cutoff =
        window_start_override.unwrap_or_else(|| now - Duration::hours(window_hours.max(1) as i64));
    let retention_cutoff = now - Duration::hours((window_hours.max(1) * 2).max(48) as i64);

    let mut cache = load_cache(data_dir);
    let mut cache_dirty = false;

    let mut summary = TranscriptWindowSummary::default();
    let mut model_map: BTreeMap<String, AgyModelUsage> = BTreeMap::new();

    let brain_scope = brain_dir
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("brain");

    for entry in entries.flatten() {
        let conv_id = entry.file_name().to_string_lossy().to_string();
        let cache_key = format!("{brain_scope}/{conv_id}");
        let transcript = entry
            .path()
            .join(".system_generated")
            .join("logs")
            .join("transcript.jsonl");
        let Ok(meta) = fs::metadata(&transcript) else {
            continue;
        };

        // Fast skip: if file wasn't modified since retention cutoff, skip completely
        let mtime_utc = meta.modified().ok().map(DateTime::<Utc>::from);
        if let Some(mt) = mtime_utc {
            let mtime_local_date = DateTime::<Local>::from(mt).date_naive();
            if mt < window_cutoff && mtime_local_date < today_local {
                continue;
            }
        }

        let cached = cache.conversations.entry(cache_key).or_default();
        if update_cached_conversation(&transcript, cached, meta.len(), retention_cutoff) {
            cache_dirty = true;
        }
        summary.skipped_corrupted_lines += cached.skipped_corrupted_lines;

        let use_exact_only = cached.has_exact;
        let mut conv_in_today = false;
        let mut conv_in_window = false;

        for ev in &cached.events {
            if use_exact_only && !ev.exact {
                continue;
            }
            let Ok(parsed_ts) = DateTime::parse_from_rfc3339(&ev.ts) else {
                continue;
            };
            let ts_utc = parsed_ts.with_timezone(&Utc);
            let ts_local_date = ts_utc.with_timezone(&Local).date_naive();
            let active = ev.input_tokens + ev.output_tokens;

            if ts_local_date == today_local {
                conv_in_today = true;
                summary.today_active_tokens += active;
            }

            if ts_utc >= window_cutoff && ts_utc <= now {
                conv_in_window = true;
                summary.window_active_tokens += active;
                summary.window_input_tokens += ev.input_tokens;
                summary.window_output_tokens += ev.output_tokens;
                summary.window_cache_read_tokens += ev.cache_read_tokens;
                summary.window_steps += 1;
                summary.window_events.push((ts_utc, active));
                if ev.exact {
                    summary.exact_telemetry = true;
                }
                match summary.window_first_event {
                    None => summary.window_first_event = Some(ts_utc),
                    Some(prev) if ts_utc < prev => summary.window_first_event = Some(ts_utc),
                    _ => {}
                }
                if let Some(ref model_id) = ev.model {
                    let m = model_map
                        .entry(model_id.clone())
                        .or_insert_with(|| AgyModelUsage {
                            id: model_id.clone(),
                            ..Default::default()
                        });
                    m.steps += 1;
                    m.input_tokens += ev.input_tokens;
                    m.output_tokens += ev.output_tokens;
                    m.cache_read_tokens += ev.cache_read_tokens;
                }
            }
        }

        if conv_in_today {
            summary.today_conversations += 1;
        }
        if conv_in_window {
            summary.window_conversations += 1;
        }
    }

    if cache_dirty && !read_only {
        save_cache(data_dir, &cache);
    }

    let mut models: Vec<AgyModelUsage> = model_map.into_values().collect();
    models.sort_by(|a, b| {
        (b.input_tokens + b.output_tokens).cmp(&(a.input_tokens + a.output_tokens))
    });
    summary.window_models = models;
    summary
}

pub fn scan_antigravity_transcripts_window(
    data_dir: &Path,
    window_hours: u64,
) -> TranscriptWindowSummary {
    scan_antigravity_transcripts_window_since(data_dir, window_hours, None)
}

pub fn scan_antigravity_transcripts_window_since(
    data_dir: &Path,
    window_hours: u64,
    window_start_override: Option<DateTime<Utc>>,
) -> TranscriptWindowSummary {
    scan_antigravity_transcripts_window_since_with_options(
        data_dir,
        window_hours,
        window_start_override,
        false,
    )
}

pub fn scan_brain_dirs_window_since_with_options(
    brain_dirs: &[PathBuf],
    data_dir: &Path,
    window_hours: u64,
    window_start_override: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
    read_only: bool,
) -> TranscriptWindowSummary {
    if brain_dirs.is_empty() {
        return TranscriptWindowSummary::default();
    }
    if brain_dirs.len() == 1 {
        return scan_brain_dir_window_since_with_options(
            &brain_dirs[0],
            data_dir,
            window_hours,
            window_start_override,
            now,
            read_only,
        );
    }

    let mut merged = TranscriptWindowSummary::default();
    let mut model_map: BTreeMap<String, AgyModelUsage> = BTreeMap::new();

    for dir in brain_dirs {
        let part = scan_brain_dir_window_since_with_options(
            dir,
            data_dir,
            window_hours,
            window_start_override,
            now,
            read_only,
        );
        merged.today_conversations += part.today_conversations;
        merged.today_active_tokens += part.today_active_tokens;
        merged.window_conversations += part.window_conversations;
        merged.window_active_tokens += part.window_active_tokens;
        merged.window_input_tokens += part.window_input_tokens;
        merged.window_output_tokens += part.window_output_tokens;
        merged.window_cache_read_tokens += part.window_cache_read_tokens;
        merged.window_steps += part.window_steps;
        merged.exact_telemetry |= part.exact_telemetry;
        merged.window_events.extend(part.window_events);
        merged.skipped_corrupted_lines += part.skipped_corrupted_lines;
        if let Some(ts) = part.window_first_event {
            match merged.window_first_event {
                None => merged.window_first_event = Some(ts),
                Some(prev) if ts < prev => merged.window_first_event = Some(ts),
                _ => {}
            }
        }
        for m in part.window_models {
            let entry = model_map
                .entry(m.id.clone())
                .or_insert_with(|| AgyModelUsage {
                    id: m.id,
                    ..Default::default()
                });
            entry.steps += m.steps;
            entry.input_tokens += m.input_tokens;
            entry.output_tokens += m.output_tokens;
            entry.cache_read_tokens += m.cache_read_tokens;
        }
    }

    let mut models: Vec<AgyModelUsage> = model_map.into_values().collect();
    models.sort_by(|a, b| {
        (b.input_tokens + b.output_tokens).cmp(&(a.input_tokens + a.output_tokens))
    });
    merged.window_models = models;
    merged
}

pub fn scan_antigravity_transcripts_window_since_with_options(
    data_dir: &Path,
    window_hours: u64,
    window_start_override: Option<DateTime<Utc>>,
    read_only: bool,
) -> TranscriptWindowSummary {
    let dirs = antigravity_brain_dirs();
    scan_brain_dirs_window_since_with_options(
        &dirs,
        data_dir,
        window_hours,
        window_start_override,
        Utc::now(),
        read_only,
    )
}

/// Backward-compatible wrapper returning `(conversations_today, active_tokens_today)`
/// using the exact incremental parser.
pub fn scan_antigravity_transcripts_today() -> (usize, usize) {
    let data_dir = crate::config::resolve_data_dir();
    let s = scan_antigravity_transcripts_window(&data_dir, 5);
    (s.today_conversations, s.today_active_tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_brain_scanner_merges_dirs_without_cache_collision() {
        let tmp = std::env::temp_dir().join(format!("ecollm_multibrain_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let data_dir = tmp.join("data");
        let b1 = tmp.join("antigravity").join("brain");
        let b2 = tmp.join("antigravity-ide").join("brain");
        let l1 = b1.join("same-conv-id").join(".system_generated").join("logs");
        let l2 = b2.join("same-conv-id").join(".system_generated").join("logs");
        fs::create_dir_all(&l1).unwrap();
        fs::create_dir_all(&l2).unwrap();

        let now = Utc::now();
        let ts = now.to_rfc3339();
        let line1 = format!(
            r#"{{"created_at":"{ts}","model":"gemini-3","input_tokens":100,"output_tokens":50,"cache_read_tokens":10}}"#
        );
        let line2 = format!(
            r#"{{"created_at":"{ts}","model":"gemini-3","input_tokens":200,"output_tokens":80,"cache_read_tokens":20}}"#
        );
        fs::write(l1.join("transcript.jsonl"), format!("{line1}\n")).unwrap();
        fs::write(l2.join("transcript.jsonl"), format!("{line2}\n")).unwrap();

        let summary = scan_brain_dirs_window_since_with_options(
            &[b1, b2],
            &data_dir,
            5,
            None,
            now + Duration::seconds(5),
            false,
        );
        assert_eq!(summary.window_conversations, 2);
        assert_eq!(summary.window_steps, 2);
        assert_eq!(summary.window_input_tokens, 300);
        assert_eq!(summary.window_output_tokens, 130);
        assert_eq!(summary.window_active_tokens, 430);
        assert_eq!(summary.window_models.len(), 1);
        assert_eq!(summary.window_models[0].steps, 2);

        let _ = fs::remove_dir_all(&tmp);
    }
}
