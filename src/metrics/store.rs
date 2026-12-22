use chrono::{DateTime, Duration, Local, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricEntry {
    pub timestamp: String,
    pub conversation_id: Option<String>,
    pub category: String,
    pub command_preview: String,
    pub raw_bytes: usize,
    pub compressed_bytes: usize,
    pub raw_tokens: usize,
    pub compressed_tokens: usize,
    pub saved_tokens: usize,
    pub exit_code: i32,
    pub duration_ms: u64,
    pub cache_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct CategoryStats {
    pub commands: usize,
    pub raw_tokens: usize,
    pub compressed_tokens: usize,
    pub saved_tokens: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct FilterEffectiveness {
    pub category: String,
    pub commands: usize,
    pub raw_tokens: usize,
    pub compressed_tokens: usize,
    pub saved_tokens: usize,
    pub saved_percent: f64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RecentCommandMetric {
    pub timestamp: String,
    pub category: String,
    pub command_preview: String,
    pub raw_tokens: usize,
    pub compressed_tokens: usize,
    pub saved_tokens: usize,
    pub saved_percent: f64,
    pub cache_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct StatsSummary {
    pub total_commands: usize,
    pub compressed_commands: usize,
    pub total_raw_tokens: usize,
    pub total_compressed_tokens: usize,
    pub total_saved_tokens: usize,
    pub saved_percent: f64,
    pub today_commands: usize,
    pub today_saved_tokens: usize,
    pub today_raw_tokens: usize,
    pub today_compressed_tokens: usize,
    pub today_opencode_saved_tokens: usize,
    pub today_terminal_saved_tokens: usize,
    pub today_opencode_runs: usize,
    pub by_category: BTreeMap<String, CategoryStats>,
}

pub fn metrics_path(data_dir: &Path) -> PathBuf {
    data_dir.join("metrics.jsonl")
}

pub fn now_iso() -> String {
    Utc::now().to_rfc3339()
}

pub fn log_metric(data_dir: &Path, entry: &MetricEntry) -> io::Result<()> {
    fs::create_dir_all(data_dir)?;
    let path = metrics_path(data_dir);
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    let line = serde_json::to_string(entry)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    writeln!(file, "{line}")
}

pub fn read_metrics(data_dir: &Path) -> Vec<MetricEntry> {
    let path = metrics_path(data_dir);
    let Ok(file) = fs::File::open(path) else {
        return Vec::new();
    };
    let reader = BufReader::new(file);
    let mut entries = Vec::new();
    for line in reader.lines().map_while(Result::ok) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(entry) = serde_json::from_str::<MetricEntry>(trimmed) {
            entries.push(entry);
        }
    }
    entries
}

pub fn parse_rfc3339_utc(ts: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(ts)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

pub fn compute_stats(entries: &[MetricEntry], conversation_filter: Option<&str>) -> StatsSummary {
    let today_prefix = Local::now().format("%Y-%m-%d").to_string();
    let utc_today_prefix = Utc::now().format("%Y-%m-%d").to_string();
    let mut summary = StatsSummary::default();

    for e in entries {
        if let Some(conv) = conversation_filter {
            if e.conversation_id.as_deref() != Some(conv) {
                continue;
            }
        }
        summary.total_commands += 1;
        if e.saved_tokens > 0 {
            summary.compressed_commands += 1;
        }
        summary.total_raw_tokens += e.raw_tokens;
        summary.total_compressed_tokens += e.compressed_tokens;
        summary.total_saved_tokens += e.saved_tokens;

        if e.timestamp.starts_with(&today_prefix) || e.timestamp.starts_with(&utc_today_prefix) {
            summary.today_commands += 1;
            summary.today_saved_tokens += e.saved_tokens;
            summary.today_raw_tokens += e.raw_tokens;
            summary.today_compressed_tokens += e.compressed_tokens;
            if e.category == "opencode" {
                summary.today_opencode_saved_tokens += e.saved_tokens;
                summary.today_opencode_runs += 1;
            } else {
                summary.today_terminal_saved_tokens += e.saved_tokens;
            }
        }

        let cat = summary.by_category.entry(e.category.clone()).or_default();
        cat.commands += 1;
        cat.raw_tokens += e.raw_tokens;
        cat.compressed_tokens += e.compressed_tokens;
        cat.saved_tokens += e.saved_tokens;
    }

    if summary.total_raw_tokens > 0 {
        summary.saved_percent =
            (summary.total_saved_tokens as f64 / summary.total_raw_tokens as f64) * 100.0;
    }
    summary
}

pub fn compute_filter_effectiveness(
    entries: &[MetricEntry],
    window_hours: u64,
    now: DateTime<Utc>,
) -> Vec<FilterEffectiveness> {
    let cutoff = now - Duration::hours(window_hours.max(1) as i64);
    let mut by_cat: BTreeMap<String, CategoryStats> = BTreeMap::new();

    for e in entries {
        if let Some(ts) = parse_rfc3339_utc(&e.timestamp) {
            if ts < cutoff {
                continue;
            }
        }
        let cat = by_cat.entry(e.category.clone()).or_default();
        cat.commands += 1;
        cat.raw_tokens += e.raw_tokens;
        cat.compressed_tokens += e.compressed_tokens;
        cat.saved_tokens += e.saved_tokens;
    }

    // If no entries in the rolling window, fall back to all-time breakdown
    if by_cat.is_empty() {
        for e in entries {
            let cat = by_cat.entry(e.category.clone()).or_default();
            cat.commands += 1;
            cat.raw_tokens += e.raw_tokens;
            cat.compressed_tokens += e.compressed_tokens;
            cat.saved_tokens += e.saved_tokens;
        }
    }

    let mut list: Vec<FilterEffectiveness> = by_cat
        .into_iter()
        .map(|(category, stats)| {
            let saved_percent = if stats.raw_tokens > 0 {
                (stats.saved_tokens as f64 / stats.raw_tokens as f64) * 100.0
            } else {
                0.0
            };
            FilterEffectiveness {
                category,
                commands: stats.commands,
                raw_tokens: stats.raw_tokens,
                compressed_tokens: stats.compressed_tokens,
                saved_tokens: stats.saved_tokens,
                saved_percent,
            }
        })
        .collect();

    list.sort_by(|a, b| b.saved_tokens.cmp(&a.saved_tokens));
    list
}

pub fn compute_recent_commands(entries: &[MetricEntry], limit: usize) -> Vec<RecentCommandMetric> {
    entries
        .iter()
        .rev()
        .take(limit)
        .map(|e| {
            let saved_percent = if e.raw_tokens > 0 {
                (e.saved_tokens as f64 / e.raw_tokens as f64) * 100.0
            } else {
                0.0
            };
            RecentCommandMetric {
                timestamp: e.timestamp.clone(),
                category: e.category.clone(),
                command_preview: e.command_preview.clone(),
                raw_tokens: e.raw_tokens,
                compressed_tokens: e.compressed_tokens,
                saved_tokens: e.saved_tokens,
                saved_percent,
                cache_id: e.cache_id.clone(),
            }
        })
        .collect()
}

pub fn format_stats_human(summary: &StatsSummary) -> String {
    let mut out = String::new();
    out.push_str("EcoLLM Token Savings Summary\n");
    out.push_str("============================\n");
    out.push_str(&format!(
        "Commands tracked : {} ({} compressed)\n",
        summary.total_commands, summary.compressed_commands
    ));
    out.push_str(&format!(
        "Tokens saved     : {} / {} ({:.1}%)\n",
        summary.total_saved_tokens, summary.total_raw_tokens, summary.saved_percent
    ));
    out.push_str(&format!(
        "Today            : {} saved across {} commands\n",
        summary.today_saved_tokens, summary.today_commands
    ));

    if !summary.by_category.is_empty() {
        out.push_str("\nBy category:\n");
        for (cat, stats) in &summary.by_category {
            let pct = if stats.raw_tokens > 0 {
                (stats.saved_tokens as f64 / stats.raw_tokens as f64) * 100.0
            } else {
                0.0
            };
            out.push_str(&format!(
                "  {:<10} {:>4} cmds | {:>7} saved ({:.1}%)\n",
                cat, stats.commands, stats.saved_tokens, pct
            ));
        }
    }
    out
}
