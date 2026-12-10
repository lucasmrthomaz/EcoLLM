use crate::config::Config;
use chrono::{Local, Utc};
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

#[derive(Debug, Clone, Serialize)]
pub struct GaugeSnapshot {
    pub daily_quota_tokens: usize,
    pub today_antigravity_used_tokens: usize,
    pub today_without_ecollm_tokens: usize,
    pub today_saved_tokens: usize,
    pub today_terminal_saved_tokens: usize,
    pub today_opencode_saved_tokens: usize,
    pub today_opencode_runs: usize,
    pub all_time_saved_tokens: usize,
    pub all_time_raw_tokens: usize,
    pub all_time_saved_percent: f64,
    pub used_percent: f64,
    pub without_ecollm_percent: f64,
    pub remaining_percent: f64,
    pub zone: String,
    pub autonomy_multiplier: f64,
    pub profile: String,
    pub opencode_enabled: bool,
    pub opencode_installed: bool,
    pub opencode_version: Option<String>,
}

pub fn build_gauge_snapshot(
    cfg: &Config,
    summary: &StatsSummary,
    oc_installed: bool,
    oc_version: Option<String>,
) -> GaugeSnapshot {
    let daily_quota = cfg.daily_quota_tokens.max(1);
    let used_percent =
        ((summary.today_compressed_tokens as f64 / daily_quota as f64) * 100.0).min(100.0);
    let without_ecollm_percent =
        ((summary.today_raw_tokens as f64 / daily_quota as f64) * 100.0).min(100.0);
    let remaining_percent = (100.0 - used_percent).max(0.0);
    let zone = if remaining_percent > 45.0 {
        "green".to_string()
    } else if remaining_percent >= 20.0 {
        "amber".to_string()
    } else {
        "red".to_string()
    };
    let autonomy_multiplier = if summary.today_compressed_tokens > 0 {
        summary.today_raw_tokens as f64 / summary.today_compressed_tokens as f64
    } else if summary.today_raw_tokens > 0 {
        summary.today_raw_tokens as f64
    } else {
        1.0
    };

    GaugeSnapshot {
        daily_quota_tokens: cfg.daily_quota_tokens,
        today_antigravity_used_tokens: summary.today_compressed_tokens,
        today_without_ecollm_tokens: summary.today_raw_tokens,
        today_saved_tokens: summary.today_saved_tokens,
        today_terminal_saved_tokens: summary.today_terminal_saved_tokens,
        today_opencode_saved_tokens: summary.today_opencode_saved_tokens,
        today_opencode_runs: summary.today_opencode_runs,
        all_time_saved_tokens: summary.total_saved_tokens,
        all_time_raw_tokens: summary.total_raw_tokens,
        all_time_saved_percent: summary.saved_percent,
        used_percent,
        without_ecollm_percent,
        remaining_percent,
        zone,
        autonomy_multiplier,
        profile: cfg.profile.to_string(),
        opencode_enabled: cfg.opencode.enabled,
        opencode_installed: oc_installed,
        opencode_version: oc_version,
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Profile};
    use std::env;

    #[test]
    fn log_and_aggregate_metrics() {
        let tmp = env::temp_dir().join(format!("ecollm_metrics_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);

        let e1 = MetricEntry {
            timestamp: now_iso(),
            conversation_id: Some("conv-1".to_string()),
            category: "git".to_string(),
            command_preview: "git status".to_string(),
            raw_bytes: 1000,
            compressed_bytes: 200,
            raw_tokens: 250,
            compressed_tokens: 50,
            saved_tokens: 200,
            exit_code: 0,
            duration_ms: 12,
            cache_id: Some("abcd1234".to_string()),
        };
        let e2 = MetricEntry {
            timestamp: now_iso(),
            conversation_id: Some("conv-2".to_string()),
            category: "test".to_string(),
            command_preview: "cargo test".to_string(),
            raw_bytes: 2000,
            compressed_bytes: 400,
            raw_tokens: 500,
            compressed_tokens: 100,
            saved_tokens: 400,
            exit_code: 0,
            duration_ms: 85,
            cache_id: Some("efgh5678".to_string()),
        };

        log_metric(&tmp, &e1).unwrap();
        log_metric(&tmp, &e2).unwrap();

        let entries = read_metrics(&tmp);
        assert_eq!(entries.len(), 2);

        let all = compute_stats(&entries, None);
        assert_eq!(all.total_saved_tokens, 600);
        assert_eq!(all.total_commands, 2);

        let c1 = compute_stats(&entries, Some("conv-1"));
        assert_eq!(c1.total_saved_tokens, 200);
        assert_eq!(c1.total_commands, 1);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn build_gauge_snapshot_zones_and_today_fields() {
        let today = now_iso();
        let entries = vec![
            MetricEntry {
                timestamp: today.clone(),
                conversation_id: Some("c1".to_string()),
                category: "git".to_string(),
                command_preview: "git status".to_string(),
                raw_bytes: 1000,
                compressed_bytes: 200,
                raw_tokens: 1000,
                compressed_tokens: 200,
                saved_tokens: 800,
                exit_code: 0,
                duration_ms: 5,
                cache_id: None,
            },
            MetricEntry {
                timestamp: today,
                conversation_id: Some("c1".to_string()),
                category: "opencode".to_string(),
                command_preview: "delegate".to_string(),
                raw_bytes: 1000,
                compressed_bytes: 100,
                raw_tokens: 500,
                compressed_tokens: 100,
                saved_tokens: 400,
                exit_code: 0,
                duration_ms: 10,
                cache_id: None,
            },
        ];
        let summary = compute_stats(&entries, None);
        assert_eq!(summary.today_raw_tokens, 1500);
        assert_eq!(summary.today_compressed_tokens, 300);
        assert_eq!(summary.today_saved_tokens, 1200);
        assert_eq!(summary.today_terminal_saved_tokens, 800);
        assert_eq!(summary.today_opencode_saved_tokens, 400);
        assert_eq!(summary.today_opencode_runs, 1);

        let cfg = Config {
            profile: Profile::Balanced,
            daily_quota_tokens: 1000,
            ..Default::default()
        };

        let green = build_gauge_snapshot(&cfg, &summary, true, Some("2.5.1".to_string()));
        assert_eq!(green.zone, "green"); // remaining 70%
        assert_eq!(green.today_antigravity_used_tokens, 300);
        assert_eq!(green.today_without_ecollm_tokens, 1500);
        assert!(green.autonomy_multiplier > 4.9 && green.autonomy_multiplier < 5.1);
        assert_eq!(green.profile, "balanced");
        assert!(green.opencode_installed);
        assert_eq!(green.opencode_version.as_deref(), Some("2.5.1"));

        // amber: used 70% => remaining 30%
        let mut amber_summary = summary.clone();
        amber_summary.today_compressed_tokens = 700;
        amber_summary.today_raw_tokens = 1000;
        let amber = build_gauge_snapshot(&cfg, &amber_summary, false, None);
        assert_eq!(amber.zone, "amber");

        // red: used 90% => remaining 10%
        let mut red_summary = summary.clone();
        red_summary.today_compressed_tokens = 900;
        red_summary.today_raw_tokens = 1000;
        let red = build_gauge_snapshot(&cfg, &red_summary, false, None);
        assert_eq!(red.zone, "red");
    }
}
