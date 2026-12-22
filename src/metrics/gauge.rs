use crate::config::Config;
use crate::metrics::store::{
    compute_filter_effectiveness, compute_recent_commands, parse_rfc3339_utc, read_metrics,
    FilterEffectiveness, MetricEntry, RecentCommandMetric, StatsSummary,
};
use crate::metrics::transcript::{
    scan_antigravity_transcripts_window, AgyModelUsage, TranscriptWindowSummary,
};
use crate::metrics::window::{
    format_duration_hm, parse_window_start, update_and_get_window_resets_detailed,
};
use crate::opencode::{OpenCodeHealthSnapshot, OpenCodeTodayStats};
use chrono::{DateTime, Duration, Local, Utc};
use serde::Serialize;

#[derive(Debug, Clone, Serialize, Default)]
pub struct WindowMetrics {
    pub agy_window_hours: u64,
    pub oc_window_hours: u64,
    pub agy_window_start: Option<String>,
    pub oc_window_start: Option<String>,
    pub agy_window_tokens: usize,
    pub agy_window_input_tokens: usize,
    pub agy_window_output_tokens: usize,
    pub agy_window_cache_read_tokens: usize,
    pub agy_window_steps: usize,
    pub agy_window_conversations: usize,
    pub agy_exact_telemetry: bool,
    pub agy_models: Vec<AgyModelUsage>,
    pub oc_window_tokens: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct BurnRateMetrics {
    pub elapsed_minutes: f64,
    pub agy_tokens_per_hour: f64,
    pub oc_tokens_per_hour: f64,
    pub agy_eta_minutes: Option<u64>,
    pub oc_eta_minutes: Option<u64>,
    pub agy_eta_label: Option<String>,
    pub oc_eta_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct SparklineBucket {
    pub label: String,
    pub start_iso: String,
    pub agy_tokens: usize,
    pub saved_tokens: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct GaugeSnapshot {
    // Antigravity (local) fields (backward-compatible)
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

    // OpenCode fields (backward-compatible)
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

    // Additive v2 precision & cockpit blocks
    pub window: WindowMetrics,
    pub burn_rate: BurnRateMetrics,
    pub sparkline: Vec<SparklineBucket>,
    pub filter_effectiveness: Vec<FilterEffectiveness>,
    pub recent_commands: Vec<RecentCommandMetric>,
    pub opencode_health: OpenCodeHealthSnapshot,
}

fn format_eta(mins: u64) -> String {
    if mins >= 60 {
        let h = mins / 60;
        let m = mins % 60;
        format!("{h}h {m}m")
    } else {
        format!("{mins}m")
    }
}

pub fn compute_burn_rate(
    agy_used: usize,
    agy_quota: usize,
    oc_used: usize,
    oc_quota: usize,
    window_start_iso: &Option<String>,
    window_hours: u64,
    now: DateTime<Utc>,
) -> BurnRateMetrics {
    let elapsed_secs = parse_window_start(window_start_iso)
        .map(|s| (now - s).num_seconds().max(60) as f64)
        .unwrap_or_else(|| {
            if agy_used > 0 || oc_used > 0 {
                (window_hours.max(1) as f64 * 3600.0).min(1800.0)
            } else {
                0.0
            }
        });

    if elapsed_secs <= 0.0 {
        return BurnRateMetrics::default();
    }

    let elapsed_hours = (elapsed_secs / 3600.0).max(1.0 / 60.0);
    let agy_tph = agy_used as f64 / elapsed_hours;
    let oc_tph = oc_used as f64 / elapsed_hours;

    let agy_remaining = agy_quota.saturating_sub(agy_used) as f64;
    let agy_eta_minutes = if agy_tph > 1.0 && agy_remaining > 0.0 {
        Some(((agy_remaining / agy_tph) * 60.0).round() as u64)
    } else if agy_used >= agy_quota && agy_quota > 0 {
        Some(0)
    } else {
        None
    };

    let oc_eta_minutes = if oc_quota > 0 && oc_tph > 1.0 {
        let oc_remaining = oc_quota.saturating_sub(oc_used) as f64;
        if oc_remaining > 0.0 {
            Some(((oc_remaining / oc_tph) * 60.0).round() as u64)
        } else {
            Some(0)
        }
    } else {
        None
    };

    BurnRateMetrics {
        elapsed_minutes: (elapsed_secs / 60.0).round(),
        agy_tokens_per_hour: agy_tph.round(),
        oc_tokens_per_hour: oc_tph.round(),
        agy_eta_label: agy_eta_minutes.map(format_eta),
        oc_eta_label: oc_eta_minutes.map(format_eta),
        agy_eta_minutes,
        oc_eta_minutes,
    }
}

pub fn build_sparkline_buckets(
    window_events: &[(DateTime<Utc>, usize)],
    metric_entries: &[MetricEntry],
    window_hours: u64,
    bucket_count: usize,
    now: DateTime<Utc>,
) -> Vec<SparklineBucket> {
    let count = bucket_count.max(1);
    let total_secs = (window_hours.max(1) as i64) * 3600;
    let step_secs = (total_secs / count as i64).max(60);
    let start = now - Duration::seconds(total_secs);

    let mut buckets: Vec<SparklineBucket> = (0..count)
        .map(|i| {
            let b_start = start + Duration::seconds(step_secs * i as i64);
            let local_label = b_start.with_timezone(&Local).format("%H:%M").to_string();
            SparklineBucket {
                label: local_label,
                start_iso: b_start.to_rfc3339(),
                agy_tokens: 0,
                saved_tokens: 0,
            }
        })
        .collect();

    for (ts, toks) in window_events {
        let diff = (*ts - start).num_seconds();
        if diff >= 0 && diff <= total_secs {
            let idx = ((diff / step_secs) as usize).min(count - 1);
            buckets[idx].agy_tokens += *toks;
        }
    }

    for entry in metric_entries {
        if let Some(ts) = parse_rfc3339_utc(&entry.timestamp) {
            let diff = (ts - start).num_seconds();
            if diff >= 0 && diff <= total_secs {
                let idx = ((diff / step_secs) as usize).min(count - 1);
                buckets[idx].saved_tokens += entry.saved_tokens;
            }
        }
    }

    buckets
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

    let opencode_health = OpenCodeHealthSnapshot::from_basic(cfg.opencode.enabled, oc_installed);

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
        window: WindowMetrics {
            agy_window_hours: cfg.agy_window_hours,
            oc_window_hours: cfg.oc_window_hours,
            agy_window_tokens: agy_transcript_tokens,
            agy_window_conversations: agy_convs,
            oc_window_tokens: oc_stats.total_active_tokens,
            ..Default::default()
        },
        burn_rate: BurnRateMetrics::default(),
        sparkline: Vec::new(),
        filter_effectiveness: Vec::new(),
        recent_commands: Vec::new(),
        opencode_health,
    }
}

pub fn build_gauge_snapshot(
    cfg: &Config,
    summary: &StatsSummary,
    oc_installed: bool,
    oc_version: Option<String>,
    oc_stats: &OpenCodeTodayStats,
) -> GaugeSnapshot {
    let data_dir = crate::config::resolve_data_dir();
    let now = Utc::now();
    let transcript_summary: TranscriptWindowSummary =
        scan_antigravity_transcripts_window(&data_dir, cfg.agy_window_hours);

    // Prefer exact rolling-window active tokens when present, falling back to today totals
    let agy_tokens_for_gauge = if transcript_summary.window_active_tokens > 0 {
        transcript_summary.window_active_tokens
    } else {
        transcript_summary.today_active_tokens
    };
    let agy_convs_for_gauge = if transcript_summary.window_conversations > 0 {
        transcript_summary.window_conversations
    } else {
        transcript_summary.today_conversations
    };

    let mut snapshot = build_gauge_snapshot_with_sources(
        cfg,
        summary,
        oc_installed,
        oc_version,
        oc_stats,
        agy_convs_for_gauge,
        agy_tokens_for_gauge,
    );

    let (agy_resets, oc_resets, agy_start, oc_start) = update_and_get_window_resets_detailed(
        &data_dir,
        snapshot.today_antigravity_used_tokens,
        oc_stats.total_active_tokens,
        cfg.agy_window_hours,
        cfg.oc_window_hours,
        transcript_summary.window_first_event,
        None,
    );

    snapshot.agy_resets_in_secs = agy_resets;
    snapshot.oc_resets_in_secs = oc_resets;
    snapshot.agy_resets_in = agy_resets.map(format_duration_hm);
    snapshot.oc_resets_in = oc_resets.map(format_duration_hm);

    snapshot.window = WindowMetrics {
        agy_window_hours: cfg.agy_window_hours,
        oc_window_hours: cfg.oc_window_hours,
        agy_window_start: agy_start.clone(),
        oc_window_start: oc_start,
        agy_window_tokens: transcript_summary.window_active_tokens,
        agy_window_input_tokens: transcript_summary.window_input_tokens,
        agy_window_output_tokens: transcript_summary.window_output_tokens,
        agy_window_cache_read_tokens: transcript_summary.window_cache_read_tokens,
        agy_window_steps: transcript_summary.window_steps,
        agy_window_conversations: transcript_summary.window_conversations,
        agy_exact_telemetry: transcript_summary.exact_telemetry,
        agy_models: transcript_summary.window_models,
        oc_window_tokens: oc_stats.total_active_tokens,
    };

    snapshot.burn_rate = compute_burn_rate(
        snapshot.today_antigravity_used_tokens,
        cfg.daily_quota_tokens,
        oc_stats.total_active_tokens,
        cfg.opencode_daily_quota_tokens,
        &agy_start,
        cfg.agy_window_hours,
        now,
    );

    let entries = read_metrics(&data_dir);
    snapshot.sparkline = build_sparkline_buckets(
        &transcript_summary.window_events,
        &entries,
        cfg.agy_window_hours,
        10,
        now,
    );
    snapshot.filter_effectiveness =
        compute_filter_effectiveness(&entries, cfg.agy_window_hours, now);
    snapshot.recent_commands = compute_recent_commands(&entries, 8);
    snapshot.opencode_health =
        crate::opencode::quota_guard::get_health_snapshot(&data_dir, cfg.opencode.enabled, oc_installed);

    snapshot
}
