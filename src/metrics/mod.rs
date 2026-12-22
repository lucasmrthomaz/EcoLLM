pub mod gauge;
pub mod store;
pub mod transcript;
pub mod window;

#[allow(unused_imports)]
pub use gauge::{
    apply_agy_preset, build_gauge_snapshot, build_gauge_snapshot_detailed,
    build_gauge_snapshot_readonly, build_gauge_snapshot_with_sources, build_sparkline_buckets,
    calibrate_agy_quota, compute_burn_rate, resolve_agy_mode, BurnRateMetrics, GaugeSnapshot,
    SparklineBucket, WindowMetrics,
};
#[allow(unused_imports)]
pub use store::{
    compute_filter_effectiveness, compute_recent_commands, compute_stats, format_stats_human,
    log_metric, metrics_path, now_iso, read_metrics, CategoryStats, FilterEffectiveness,
    MetricEntry, RecentCommandMetric, StatsSummary,
};
#[allow(unused_imports)]
pub use transcript::{
    scan_antigravity_transcripts_today, scan_antigravity_transcripts_window,
    scan_antigravity_transcripts_window_since_with_options, scan_brain_dir_window,
    scan_brain_dir_window_since_with_options, AgyModelUsage, TranscriptWindowSummary,
};
#[allow(unused_imports)]
pub use window::{
    compute_window_resets_readonly, format_duration_hm, get_pinned_agy_window_start,
    parse_duration_hm, pin_agy_window_resets_in, quota_windows_path,
    update_and_get_window_resets, update_and_get_window_resets_detailed, QuotaWindows,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Profile};
    use crate::metrics::window::save_quota_windows;
    use crate::opencode::OpenCodeTodayStats;
    use chrono::{Duration, Utc};
    use std::env;
    use std::fs;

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

        let eff = compute_filter_effectiveness(&entries, 5, Utc::now());
        assert_eq!(eff.len(), 2);
        assert_eq!(eff[0].category, "test");
        assert!((eff[0].saved_percent - 80.0).abs() < 0.1);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn incremental_transcript_parser_exact_and_windowed() {
        let tmp = env::temp_dir().join(format!("ecollm_transcript_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let brain = tmp.join("brain");
        let data_dir = tmp.join("data");
        let logs = brain.join("conv-a").join(".system_generated").join("logs");
        fs::create_dir_all(&logs).unwrap();
        let transcript = logs.join("transcript.jsonl");

        let now = Utc::now();
        let old_ts = (now - Duration::hours(8)).to_rfc3339();
        let recent_ts = (now - Duration::minutes(30)).to_rfc3339();
        let newer_ts = (now - Duration::minutes(5)).to_rfc3339();

        let line1 = format!(
            r#"{{"step_index":0,"type":"PLANNER_RESPONSE","created_at":"{old_ts}","model":"gemini-4-neon-medium","input_tokens":9000,"cache_read_tokens":0,"output_tokens":500}}"#
        );
        let line2 = format!(
            r#"{{"step_index":1,"type":"PLANNER_RESPONSE","created_at":"{recent_ts}","model":"gemini-4-neon-medium","input_tokens":1200,"cache_read_tokens":5000,"output_tokens":300}}"#
        );
        let line3 = format!(
            r#"{{"step_index":2,"type":"GENERIC","created_at":"{recent_ts}","content":"huge tool output that should not be double counted when exact telemetry exists"}}"#
        );
        fs::write(&transcript, format!("{line1}\n{line2}\n{line3}\n")).unwrap();

        let first = scan_brain_dir_window(&brain, &data_dir, 5, now);
        assert!(first.exact_telemetry);
        assert_eq!(first.window_conversations, 1);
        assert_eq!(first.window_steps, 1);
        assert_eq!(first.window_input_tokens, 1200);
        assert_eq!(first.window_output_tokens, 300);
        assert_eq!(first.window_active_tokens, 1500);
        assert_eq!(first.window_cache_read_tokens, 5000);
        assert_eq!(first.window_models.len(), 1);
        assert_eq!(first.window_models[0].id, "gemini-4-neon-medium");

        // Append a new PLANNER_RESPONSE line and verify incremental offset parsing picks it up
        let line4 = format!(
            r#"{{"step_index":3,"type":"PLANNER_RESPONSE","created_at":"{newer_ts}","model":"gemini-4-neon-medium","input_tokens":800,"cache_read_tokens":6000,"output_tokens":200}}"#
        );
        let mut prev = fs::read_to_string(&transcript).unwrap();
        prev.push_str(&format!("{line4}\n"));
        fs::write(&transcript, prev).unwrap();

        let second = scan_brain_dir_window(&brain, &data_dir, 5, now);
        assert_eq!(second.window_steps, 2);
        assert_eq!(second.window_active_tokens, 2500);
        assert_eq!(second.window_cache_read_tokens, 11000);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn burn_rate_and_sparkline_calculations() {
        let now = Utc::now();
        let start = (now - Duration::hours(2)).to_rfc3339();
        let br = compute_burn_rate(100_000, 500_000, 50_000, 200_000, &Some(start), 5, now);
        assert!((br.agy_tokens_per_hour - 50_000.0).abs() < 2_000.0);
        assert!(br.agy_eta_minutes.unwrap() >= 470 && br.agy_eta_minutes.unwrap() <= 490);
        assert!(br.agy_eta_label.is_some());

        let events = vec![(now - Duration::minutes(10), 1200)];
        let buckets = build_sparkline_buckets(&events, &[], 5, 10, now);
        assert_eq!(buckets.len(), 10);
        assert_eq!(buckets.last().unwrap().agy_tokens, 1200);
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
            0,
        );
        assert_eq!(green.zone, "green");
        assert_eq!(green.today_antigravity_used_tokens, 300);
        assert_eq!(green.today_without_ecollm_tokens, 1500);
        assert_eq!(green.antigravity_conversations_today, 0);
        assert!(green.autonomy_multiplier > 4.9 && green.autonomy_multiplier < 5.1);
        assert_eq!(green.opencode_zone, "free");
        assert!(green.opencode_used_percent.is_none());
        assert_eq!(green.combined_total_tokens, 470);
        assert!(green.opencode_offload_percent > 36.0 && green.opencode_offload_percent < 37.0);
        assert_eq!(green.profile, "balanced");
        assert!(green.opencode_installed);
        assert_eq!(green.opencode_version.as_deref(), Some("2.5.1"));

        let mut amber_summary = summary.clone();
        amber_summary.today_compressed_tokens = 700;
        amber_summary.today_raw_tokens = 1000;
        let amber = build_gauge_snapshot_with_sources(
            &cfg,
            &amber_summary,
            false,
            None,
            &OpenCodeTodayStats::default(),
            0,
            0,
        );
        assert_eq!(amber.zone, "amber");

        let mut red_summary = summary.clone();
        red_summary.today_compressed_tokens = 900;
        red_summary.today_raw_tokens = 1000;
        let red = build_gauge_snapshot_with_sources(
            &cfg,
            &red_summary,
            false,
            None,
            &OpenCodeTodayStats::default(),
            0,
            0,
        );
        assert_eq!(red.zone, "red");

        let mut capped_cfg = cfg.clone();
        capped_cfg.opencode_daily_quota_tokens = 200;
        let capped =
            build_gauge_snapshot_with_sources(&capped_cfg, &summary, true, None, &oc_stats, 0, 0);
        assert_eq!(capped.opencode_zone, "red");
        assert!((capped.opencode_used_percent.unwrap() - 85.0).abs() < 0.1);
        assert!((capped.opencode_remaining_percent.unwrap() - 15.0).abs() < 0.1);
    }

    #[test]
    fn window_resets_and_duration_formatting() {
        let tmp = env::temp_dir().join(format!("ecollm_windows_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);

        let (agy, oc) = update_and_get_window_resets(&tmp, 0, 0, 5, 5);
        assert!(agy.is_none());
        assert!(oc.is_none());
        assert!(!quota_windows_path(&tmp).exists());

        let (agy, oc) = update_and_get_window_resets(&tmp, 100, 50, 5, 5);
        let agy = agy.expect("agy window");
        let oc = oc.expect("oc window");
        assert!(agy > 4 * 3600 && agy <= 5 * 3600, "agy={agy}");
        assert!(oc > 4 * 3600 && oc <= 5 * 3600, "oc={oc}");
        assert!(quota_windows_path(&tmp).exists());

        let (agy_again, _) = update_and_get_window_resets(&tmp, 0, 0, 5, 5);
        assert!(agy_again.is_some());

        let expired = (Utc::now() - Duration::hours(6)).to_rfc3339();
        save_quota_windows(
            &tmp,
            &QuotaWindows {
                agy_window_start: Some(expired.clone()),
                oc_window_start: Some(expired),
                agy_window_pinned: false,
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

    #[test]
    fn duration_parsing_pinned_window_and_presets() {
        assert_eq!(parse_duration_hm("4h 7m"), Some(4 * 3600 + 7 * 60));
        assert_eq!(parse_duration_hm("4h7m"), Some(4 * 3600 + 7 * 60));
        assert_eq!(parse_duration_hm("45m"), Some(45 * 60));
        assert_eq!(parse_duration_hm("2h"), Some(2 * 3600));
        assert_eq!(parse_duration_hm("247"), Some(247 * 60));
        assert_eq!(parse_duration_hm("invalid"), None);
        assert_eq!(parse_duration_hm(""), None);

        let tmp = env::temp_dir().join(format!("ecollm_pin_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);

        let _anchor = pin_agy_window_resets_in(&tmp, 4 * 3600 + 7 * 60, 5).unwrap();
        let earlier_ev = Utc::now() - Duration::hours(3);
        let (agy_rem, _, _, _) =
            update_and_get_window_resets_detailed(&tmp, 1000, 0, 5, 5, Some(earlier_ev), None);
        let rem = agy_rem.expect("pinned agy remaining");
        // Must remain close to 4h 7m, NOT snapped back to 2h remaining by earlier_ev
        assert!(rem > 4 * 3600 && rem <= 4 * 3600 + 7 * 60 + 5, "rem={rem}");

        let mut cfg = Config::default();
        assert_eq!(apply_agy_preset(&mut cfg, "pro").unwrap(), 5_500_000);
        assert!(cfg.agy_quota_calibrated);
        assert_eq!(apply_agy_preset(&mut cfg, "tokens").unwrap(), 0);
        assert!(!cfg.agy_quota_calibrated);

        let snap = build_gauge_snapshot_with_sources(
            &cfg,
            &StatsSummary::default(),
            true,
            None,
            &OpenCodeTodayStats::default(),
            1,
            900_000,
        );
        assert_eq!(snap.zone, "tokens");
        assert_eq!(snap.remaining_percent, 100.0);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn default_tokens_reais_mode_and_warnings() {
        let cfg = Config::default();
        assert_eq!(cfg.daily_quota_tokens, 0);
        assert!(!cfg.agy_quota_calibrated);

        let snap = build_gauge_snapshot_with_sources(
            &cfg,
            &StatsSummary::default(),
            false,
            None,
            &OpenCodeTodayStats::default(),
            2,
            150_000,
        );
        assert_eq!(snap.zone, "tokens");
        assert_eq!(snap.agy_mode, "tokens_reais");
        assert_eq!(snap.used_percent, 0.0);
        assert_eq!(snap.remaining_percent, 100.0);
        assert_eq!(snap.without_ecollm_percent, 0.0);
        assert!(snap
            .warnings
            .iter()
            .any(|w| w.contains("binary was not found")));
        assert!(snap.errors.is_empty());

        let mut cal_cfg = cfg.clone();
        cal_cfg.daily_quota_tokens = 1_000_000;
        cal_cfg.agy_quota_calibrated = true;
        let cal_snap = build_gauge_snapshot_with_sources(
            &cal_cfg,
            &StatsSummary::default(),
            true,
            Some("2.5.1".to_string()),
            &OpenCodeTodayStats {
                available: true,
                ..Default::default()
            },
            1,
            180_000,
        );
        assert_eq!(cal_snap.agy_mode, "calibrated");
        assert!(cal_snap.warnings.is_empty());
    }

    #[test]
    fn transcript_parser_skips_corrupted_non_utf8_and_defers_partial_lines_readonly() {
        let tmp = env::temp_dir().join(format!("ecollm_corrupt_tx_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let brain = tmp.join("brain");
        let data_dir = tmp.join("data");
        let logs = brain.join("conv-corrupt").join(".system_generated").join("logs");
        fs::create_dir_all(&logs).unwrap();
        let transcript = logs.join("transcript.jsonl");

        let now = Utc::now();
        let ts1 = (now - Duration::minutes(20)).to_rfc3339();
        let ts2 = (now - Duration::minutes(10)).to_rfc3339();
        let ts3 = (now - Duration::minutes(2)).to_rfc3339();

        let mut raw_bytes: Vec<u8> = Vec::new();
        raw_bytes.extend_from_slice(
            format!(
                "{{\"step_index\":0,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"{ts1}\",\"model\":\"gemini-4\",\"input_tokens\":1000,\"output_tokens\":200}}\n"
            )
            .as_bytes(),
        );
        // Complete corrupted JSON line
        raw_bytes.extend_from_slice(b"{not valid json at all\n");
        // Complete line containing invalid UTF-8 bytes
        raw_bytes.extend_from_slice(b"{\"broken\": \"\xff\xfe\xfd\n");
        // Valid line after corrupted lines
        raw_bytes.extend_from_slice(
            format!(
                "{{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"{ts2}\",\"model\":\"gemini-4\",\"input_tokens\":500,\"output_tokens\":100}}\n"
            )
            .as_bytes(),
        );
        // Trailing partial line without newline
        raw_bytes.extend_from_slice(b"{\"step_index\":2,\"type\":\"PLANNER_RESPONSE\",\"created_at\":");
        fs::write(&transcript, &raw_bytes).unwrap();

        // Read-only scan must parse both valid lines, skip 2 corrupted lines, ignore trailing partial line,
        // and NOT create transcript_cache.json
        let ro = scan_brain_dir_window_since_with_options(&brain, &data_dir, 5, None, now, true);
        assert_eq!(ro.window_steps, 2);
        assert_eq!(ro.window_active_tokens, 1800);
        assert_eq!(ro.skipped_corrupted_lines, 2);
        assert!(!data_dir.join("transcript_cache.json").exists());

        // Read-only GaugeSnapshot must also leave data_dir untouched (no transcript_cache.json, no quota_windows.json)
        let cfg = Config::default();
        let snap_ro = build_gauge_snapshot_readonly(
            &cfg,
            &StatsSummary::default(),
            true,
            None,
            &OpenCodeTodayStats {
                available: true,
                ..Default::default()
            },
            None,
            Some(&brain),
            &data_dir,
        );
        assert_eq!(snap_ro.agy_mode, "tokens_reais");
        assert_eq!(snap_ro.zone, "tokens");
        assert_eq!(snap_ro.window.agy_skipped_corrupted_lines, 2);
        assert!(!data_dir.join("transcript_cache.json").exists());
        assert!(!quota_windows_path(&data_dir).exists());

        // Normal (non-readonly) scan persists cache up to the partial trailing line
        let rw1 = scan_brain_dir_window(&brain, &data_dir, 5, now);
        assert_eq!(rw1.window_steps, 2);
        assert_eq!(rw1.skipped_corrupted_lines, 2);
        assert!(data_dir.join("transcript_cache.json").exists());

        // Complete the trailing partial line and verify next incremental poll picks it up
        let mut completed = fs::read(&transcript).unwrap();
        completed.extend_from_slice(
            format!("\"{ts3}\",\"model\":\"gemini-4\",\"input_tokens\":300,\"output_tokens\":50}}\n")
                .as_bytes(),
        );
        fs::write(&transcript, completed).unwrap();

        let rw2 = scan_brain_dir_window(&brain, &data_dir, 5, now);
        assert_eq!(rw2.window_steps, 3);
        assert_eq!(rw2.window_active_tokens, 2150);
        assert_eq!(rw2.skipped_corrupted_lines, 2);

        let _ = fs::remove_dir_all(&tmp);
    }
}
