use crate::config::Config;
use crate::opencode::OpenCodeTodayStats;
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

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct QuotaWindows {
    pub agy_window_start: Option<String>,
    pub oc_window_start: Option<String>,
}

pub fn quota_windows_path(data_dir: &Path) -> PathBuf {
    data_dir.join("quota_windows.json")
}

fn load_quota_windows(data_dir: &Path) -> QuotaWindows {
    fs::read_to_string(quota_windows_path(data_dir))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_quota_windows(data_dir: &Path, windows: &QuotaWindows) -> io::Result<()> {
    fs::create_dir_all(data_dir)?;
    let json = serde_json::to_string_pretty(windows)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    fs::write(quota_windows_path(data_dir), json)
}

fn parse_window_start(start: &Option<String>) -> Option<DateTime<Utc>> {
    start
        .as_deref()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc))
}

fn window_remaining_secs(
    start: &Option<String>,
    hours: u64,
    now: DateTime<Utc>,
) -> Option<u64> {
    let start = parse_window_start(start)?;
    let end = start + Duration::hours(hours as i64);
    Some((end - now).num_seconds().max(0) as u64)
}

fn update_window(
    start_field: &mut Option<String>,
    used: usize,
    hours: u64,
    now: DateTime<Utc>,
    dirty: &mut bool,
) -> Option<u64> {
    if used > 0 {
        let expired = match parse_window_start(start_field) {
            None => true,
            Some(start) => now >= start + Duration::hours(hours as i64),
        };
        if expired {
            *start_field = Some(now.to_rfc3339());
            *dirty = true;
        }
    }
    window_remaining_secs(start_field, hours, now)
}

/// Starts (or resets) 5-hour-style rolling windows when usage is present and
/// returns the remaining seconds for Antigravity and OpenCode respectively.
pub fn update_and_get_window_resets(
    data_dir: &Path,
    agy_used: usize,
    oc_used: usize,
    agy_hours: u64,
    oc_hours: u64,
) -> (Option<u64>, Option<u64>) {
    let mut windows = load_quota_windows(data_dir);
    let now = Utc::now();
    let mut dirty = false;

    let agy_resets = update_window(&mut windows.agy_window_start, agy_used, agy_hours, now, &mut dirty);
    let oc_resets = update_window(&mut windows.oc_window_start, oc_used, oc_hours, now, &mut dirty);

    if dirty {
        let _ = save_quota_windows(data_dir, &windows);
    }

    (agy_resets, oc_resets)
}

/// Formats seconds as a compact duration such as `"4h 12m"` or `"45m"`.
pub fn format_duration_hm(secs: u64) -> String {
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    if hours > 0 {
        format!("{hours}h {minutes}m")
    } else {
        format!("{minutes}m")
    }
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
    // Antigravity (local) fields
    pub daily_quota_tokens: usize,
    pub antigravity_transcript_tokens_today: usize,
    pub antigravity_conversations_today: usize,
    pub today_antigravity_used_tokens: usize,
    pub today_without_ecollm_tokens: usize,
    pub today_saved_tokens: usize,
    pub today_terminal_saved_tokens: usize,
    pub today_opencode_saved_tokens: usize,
    pub today_opencode_runs: usize,
    pub used_percent: f64,
    pub without_ecollm_percent: f64,
    pub remaining_percent: f64,
    pub zone: String,

    // OpenCode fields
    pub opencode_daily_quota_tokens: usize,
    pub opencode_stats: OpenCodeTodayStats,
    pub opencode_used_percent: Option<f64>,
    pub opencode_remaining_percent: Option<f64>,
    pub opencode_zone: String,

    // Rolling quota windows (first-token style)
    pub agy_window_hours: u64,
    pub oc_window_hours: u64,
    pub agy_resets_in_secs: Option<u64>,
    pub oc_resets_in_secs: Option<u64>,
    pub agy_resets_in: Option<String>,
    pub oc_resets_in: Option<String>,

    // Combined fields
    pub combined_total_tokens: usize,
    pub opencode_offload_percent: f64,
    pub autonomy_multiplier: f64,

    // Meta / all-time
    pub all_time_saved_tokens: usize,
    pub all_time_raw_tokens: usize,
    pub all_time_saved_percent: f64,
    pub profile: String,
    pub opencode_enabled: bool,
    pub opencode_installed: bool,
    pub opencode_version: Option<String>,
}

fn antigravity_brain_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Ok(up) = std::env::var("USERPROFILE") {
            let trimmed = up.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed).join(".gemini").join("antigravity").join("brain"));
            }
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            let trimmed = home.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed).join(".gemini").join("antigravity").join("brain"));
            }
        }
    }
    None
}

/// Scans Antigravity brain transcripts modified today (local date).
/// Returns (conversations_today, estimated_tokens_today) where tokens ~= sum(file_len/4).
pub fn scan_antigravity_transcripts_today() -> (usize, usize) {
    let today = Local::now().date_naive();
    let Some(base) = antigravity_brain_dir() else {
        return (0, 0);
    };
    let Ok(entries) = fs::read_dir(&base) else {
        return (0, 0);
    };

    let mut conversations_today: usize = 0;
    let mut estimated_tokens_today: usize = 0;
    for entry in entries.flatten() {
        let transcript = entry
            .path()
            .join(".system_generated")
            .join("logs")
            .join("transcript.jsonl");
        let Ok(meta) = fs::metadata(&transcript) else {
            continue;
        };
        let modified_today = meta
            .modified()
            .ok()
            .map(|t| DateTime::<Local>::from(t).date_naive() == today)
            .unwrap_or(false);
        if modified_today {
            conversations_today += 1;
            estimated_tokens_today += (meta.len() / 4) as usize;
        }
    }
    (conversations_today, estimated_tokens_today)
}

pub fn build_gauge_snapshot_with_sources(
    cfg: &Config,
    summary: &StatsSummary,
    oc_installed: bool,
    oc_version: Option<String>,
    oc_stats: &OpenCodeTodayStats,
    agy_convs: usize,
    agy_transcript_tokens: usize,
) -> GaugeSnapshot {
    let daily_quota = cfg.daily_quota_tokens.max(1);
    let today_antigravity_used_tokens = summary.today_compressed_tokens.max(agy_transcript_tokens);
    let today_without_ecollm_tokens = today_antigravity_used_tokens + summary.today_saved_tokens;

    let used_percent =
        ((today_antigravity_used_tokens as f64 / daily_quota as f64) * 100.0).min(100.0);
    let without_ecollm_percent =
        ((today_without_ecollm_tokens as f64 / daily_quota as f64) * 100.0).min(100.0);
    let remaining_percent = (100.0 - used_percent).max(0.0);
    let zone = if remaining_percent > 45.0 {
        "green".to_string()
    } else if remaining_percent >= 20.0 {
        "amber".to_string()
    } else {
        "red".to_string()
    };

    let (opencode_used_percent, opencode_remaining_percent, opencode_zone) =
        if cfg.opencode_daily_quota_tokens == 0 {
            (None, None, "free".to_string())
        } else {
            let q = cfg.opencode_daily_quota_tokens.max(1) as f64;
            let used = ((oc_stats.total_active_tokens as f64 / q) * 100.0).min(100.0);
            let rem = (100.0 - used).max(0.0);
            let z = if rem > 45.0 {
                "green".to_string()
            } else if rem >= 20.0 {
                "amber".to_string()
            } else {
                "red".to_string()
            };
            (Some(used), Some(rem), z)
        };

    let combined_total_tokens = today_antigravity_used_tokens + oc_stats.total_active_tokens;
    let opencode_offload_percent = if combined_total_tokens > 0 {
        (oc_stats.total_active_tokens as f64 / combined_total_tokens as f64) * 100.0
    } else {
        0.0
    };
    let autonomy_multiplier = if today_antigravity_used_tokens > 0 {
        today_without_ecollm_tokens as f64 / today_antigravity_used_tokens as f64
    } else if today_without_ecollm_tokens > 0 {
        today_without_ecollm_tokens as f64
    } else {
        1.0
    };

    GaugeSnapshot {
        daily_quota_tokens: cfg.daily_quota_tokens,
        antigravity_transcript_tokens_today: agy_transcript_tokens,
        antigravity_conversations_today: agy_convs,
        today_antigravity_used_tokens,
        today_without_ecollm_tokens,
        today_saved_tokens: summary.today_saved_tokens,
        today_terminal_saved_tokens: summary.today_terminal_saved_tokens,
        today_opencode_saved_tokens: summary.today_opencode_saved_tokens,
        today_opencode_runs: summary.today_opencode_runs,
        used_percent,
        without_ecollm_percent,
        remaining_percent,
        zone,
        opencode_daily_quota_tokens: cfg.opencode_daily_quota_tokens,
        opencode_stats: oc_stats.clone(),
        opencode_used_percent,
        opencode_remaining_percent,
        opencode_zone,
        agy_window_hours: cfg.agy_window_hours,
        oc_window_hours: cfg.oc_window_hours,
        agy_resets_in_secs: None,
        oc_resets_in_secs: None,
        agy_resets_in: None,
        oc_resets_in: None,
        combined_total_tokens,
        opencode_offload_percent,
        autonomy_multiplier,
        all_time_saved_tokens: summary.total_saved_tokens,
        all_time_raw_tokens: summary.total_raw_tokens,
        all_time_saved_percent: summary.saved_percent,
        profile: cfg.profile.to_string(),
        opencode_enabled: cfg.opencode.enabled,
        opencode_installed: oc_installed,
        opencode_version: oc_version,
    }
}

pub fn build_gauge_snapshot(
    cfg: &Config,
    summary: &StatsSummary,
    oc_installed: bool,
    oc_version: Option<String>,
    oc_stats: &OpenCodeTodayStats,
) -> GaugeSnapshot {
    let (agy_convs, agy_transcript_tokens) = scan_antigravity_transcripts_today();
    let mut snapshot = build_gauge_snapshot_with_sources(
        cfg,
        summary,
        oc_installed,
        oc_version,
        oc_stats,
        agy_convs,
        agy_transcript_tokens,
    );

    let data_dir = crate::config::resolve_data_dir();
    let (agy_resets, oc_resets) = update_and_get_window_resets(
        &data_dir,
        snapshot.today_antigravity_used_tokens,
        oc_stats.total_active_tokens,
        cfg.agy_window_hours,
        cfg.oc_window_hours,
    );
    snapshot.agy_resets_in_secs = agy_resets;
    snapshot.oc_resets_in_secs = oc_resets;
    snapshot.agy_resets_in = agy_resets.map(format_duration_hm);
    snapshot.oc_resets_in = oc_resets.map(format_duration_hm);
    snapshot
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
            opencode_daily_quota_tokens: 0,
            ..Default::default()
        };
        let oc_stats = OpenCodeTodayStats {
            available: true,
            sessions: 1,
            prompts: 2,
            steps: 3,
            input_tokens: 100,
            output_tokens: 50,
            reasoning_tokens: 20,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            total_active_tokens: 170,
            cost: 0.01,
            models: vec![],
        };

        let green = build_gauge_snapshot_with_sources(
            &cfg,
            &summary,
            true,
            Some("2.5.1".to_string()),
            &oc_stats,
            0,
            0, // avoid reading the host ~/.gemini/antigravity/brain
        );
        assert_eq!(green.zone, "green"); // remaining 70%
        assert_eq!(green.today_antigravity_used_tokens, 300); // max(compressed, transcript)
        assert_eq!(green.today_without_ecollm_tokens, 1500); // used + saved
        assert_eq!(green.antigravity_conversations_today, 0);
        assert!(green.autonomy_multiplier > 4.9 && green.autonomy_multiplier < 5.1);
        assert_eq!(green.opencode_zone, "free");
        assert!(green.opencode_used_percent.is_none());
        assert_eq!(green.combined_total_tokens, 470); // 300 + 170
        assert!(green.opencode_offload_percent > 36.0 && green.opencode_offload_percent < 37.0);
        assert_eq!(green.profile, "balanced");
        assert!(green.opencode_installed);
        assert_eq!(green.opencode_version.as_deref(), Some("2.5.1"));

        // amber: used 70% => remaining 30%
        let mut amber_summary = summary.clone();
        amber_summary.today_compressed_tokens = 700;
        amber_summary.today_raw_tokens = 1000;
        let amber = build_gauge_snapshot_with_sources(&cfg, &amber_summary, false, None, &OpenCodeTodayStats::default(), 0, 0);
        assert_eq!(amber.zone, "amber");

        // red: used 90% => remaining 10%
        let mut red_summary = summary.clone();
        red_summary.today_compressed_tokens = 900;
        red_summary.today_raw_tokens = 1000;
        let red = build_gauge_snapshot_with_sources(&cfg, &red_summary, false, None, &OpenCodeTodayStats::default(), 0, 0);
        assert_eq!(red.zone, "red");

        // OpenCode capped quota -> zone computed
        // 170/200 = 85% used, 15% remaining -> red
        let mut capped_cfg = cfg.clone();
        capped_cfg.opencode_daily_quota_tokens = 200;
        let capped = build_gauge_snapshot_with_sources(&capped_cfg, &summary, true, None, &oc_stats, 0, 0);
        assert_eq!(capped.opencode_zone, "red");
        assert!((capped.opencode_used_percent.unwrap() - 85.0).abs() < 0.1);
        assert!((capped.opencode_remaining_percent.unwrap() - 15.0).abs() < 0.1);
    }

    #[test]
    fn window_resets_and_duration_formatting() {
        let tmp = env::temp_dir().join(format!("ecollm_windows_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);

        // No usage -> no windows yet.
        let (agy, oc) = update_and_get_window_resets(&tmp, 0, 0, 5, 5);
        assert!(agy.is_none());
        assert!(oc.is_none());
        assert!(!quota_windows_path(&tmp).exists());

        // Usage starts a fresh window (~5h remaining).
        let (agy, oc) = update_and_get_window_resets(&tmp, 100, 50, 5, 5);
        let agy = agy.expect("agy window");
        let oc = oc.expect("oc window");
        assert!(agy > 4 * 3600 && agy <= 5 * 3600, "agy={agy}");
        assert!(oc > 4 * 3600 && oc <= 5 * 3600, "oc={oc}");
        assert!(quota_windows_path(&tmp).exists());

        // No new usage keeps the existing window active.
        let (agy_again, _) = update_and_get_window_resets(&tmp, 0, 0, 5, 5);
        assert!(agy_again.is_some());

        // An expired window is restarted when usage resumes.
        let expired = (Utc::now() - Duration::hours(6)).to_rfc3339();
        save_quota_windows(
            &tmp,
            &QuotaWindows {
                agy_window_start: Some(expired.clone()),
                oc_window_start: Some(expired),
            },
        )
        .unwrap();
        let (agy_reset, oc_reset) = update_and_get_window_resets(&tmp, 10, 10, 5, 5);
        assert!(agy_reset.expect("agy reset") > 4 * 3600);
        assert!(oc_reset.expect("oc reset") > 4 * 3600);

        assert_eq!(format_duration_hm(4 * 3600 + 12 * 60), "4h 12m");
        assert_eq!(format_duration_hm(45 * 60), "45m");
        assert_eq!(format_duration_hm(0), "0m");

        let _ = fs::remove_dir_all(&tmp);
    }
}
