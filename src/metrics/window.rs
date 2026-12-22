use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct QuotaWindows {
    pub agy_window_start: Option<String>,
    pub oc_window_start: Option<String>,
    /// True when `agy_window_start` was explicitly calibrated from the IDE's
    /// "View Usage" reset timer and must not be snapped earlier by local logs.
    #[serde(default)]
    pub agy_window_pinned: bool,
}

pub fn quota_windows_path(data_dir: &Path) -> PathBuf {
    data_dir.join("quota_windows.json")
}

pub(crate) fn load_quota_windows(data_dir: &Path) -> QuotaWindows {
    fs::read_to_string(quota_windows_path(data_dir))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub(crate) fn save_quota_windows(data_dir: &Path, windows: &QuotaWindows) -> io::Result<()> {
    fs::create_dir_all(data_dir)?;
    let json = serde_json::to_string_pretty(windows)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    fs::write(quota_windows_path(data_dir), json)
}

pub fn parse_window_start(start: &Option<String>) -> Option<DateTime<Utc>> {
    start
        .as_deref()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc))
}

pub fn window_remaining_secs(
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
    pinned: &mut bool,
    used: usize,
    hours: u64,
    now: DateTime<Utc>,
    observed_first_event: Option<DateTime<Utc>>,
    dirty: &mut bool,
) -> Option<u64> {
    let window_dur = Duration::hours(hours.max(1) as i64);
    let cutoff = now - window_dur;

    // Filter observed first event so it falls within the active rolling window.
    let valid_first = observed_first_event.filter(|ts| *ts >= cutoff && *ts <= now);

    if used > 0 {
        let expired = match parse_window_start(start_field) {
            None => true,
            Some(start) => now >= start + window_dur,
        };
        if expired {
            let anchor = valid_first.unwrap_or(now);
            *start_field = Some(anchor.to_rfc3339());
            if *pinned {
                *pinned = false;
            }
            *dirty = true;
        } else if !*pinned {
            if let (Some(current_start), Some(first_ev)) =
                (parse_window_start(start_field), valid_first)
            {
                // If we discovered an earlier real event inside the active window, align to it.
                if first_ev < current_start {
                    *start_field = Some(first_ev.to_rfc3339());
                    *dirty = true;
                }
            }
        }
    }
    window_remaining_secs(start_field, hours, now)
}

/// Starts (or resets) 5-hour-style rolling windows when usage is present and
/// returns the remaining seconds for Antigravity and OpenCode respectively.
#[allow(dead_code)]
pub fn update_and_get_window_resets(
    data_dir: &Path,
    agy_used: usize,
    oc_used: usize,
    agy_hours: u64,
    oc_hours: u64,
) -> (Option<u64>, Option<u64>) {
    let (agy, oc, _, _) = update_and_get_window_resets_detailed(
        data_dir,
        agy_used,
        oc_used,
        agy_hours,
        oc_hours,
        None,
        None,
    );
    (agy, oc)
}

pub fn update_and_get_window_resets_detailed(
    data_dir: &Path,
    agy_used: usize,
    oc_used: usize,
    agy_hours: u64,
    oc_hours: u64,
    agy_first_event: Option<DateTime<Utc>>,
    oc_first_event: Option<DateTime<Utc>>,
) -> (Option<u64>, Option<u64>, Option<String>, Option<String>) {
    compute_window_resets_internal(
        data_dir,
        agy_used,
        oc_used,
        agy_hours,
        oc_hours,
        agy_first_event,
        oc_first_event,
        true,
    )
}

/// Strictly read-only variant of `update_and_get_window_resets_detailed`.
/// Computes rolling window resets in memory without creating or mutating `quota_windows.json`.
pub fn compute_window_resets_readonly(
    data_dir: &Path,
    agy_used: usize,
    oc_used: usize,
    agy_hours: u64,
    oc_hours: u64,
    agy_first_event: Option<DateTime<Utc>>,
    oc_first_event: Option<DateTime<Utc>>,
) -> (Option<u64>, Option<u64>, Option<String>, Option<String>) {
    compute_window_resets_internal(
        data_dir,
        agy_used,
        oc_used,
        agy_hours,
        oc_hours,
        agy_first_event,
        oc_first_event,
        false,
    )
}

fn compute_window_resets_internal(
    data_dir: &Path,
    agy_used: usize,
    oc_used: usize,
    agy_hours: u64,
    oc_hours: u64,
    agy_first_event: Option<DateTime<Utc>>,
    oc_first_event: Option<DateTime<Utc>>,
    persist: bool,
) -> (Option<u64>, Option<u64>, Option<String>, Option<String>) {
    let mut windows = load_quota_windows(data_dir);
    let now = Utc::now();
    let mut dirty = false;

    let agy_resets = update_window(
        &mut windows.agy_window_start,
        &mut windows.agy_window_pinned,
        agy_used,
        agy_hours,
        now,
        agy_first_event,
        &mut dirty,
    );
    let mut oc_pinned = false;
    let oc_resets = update_window(
        &mut windows.oc_window_start,
        &mut oc_pinned,
        oc_used,
        oc_hours,
        now,
        oc_first_event,
        &mut dirty,
    );

    if persist && dirty {
        let _ = save_quota_windows(data_dir, &windows);
    }

    (
        agy_resets,
        oc_resets,
        windows.agy_window_start,
        windows.oc_window_start,
    )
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

/// Parses a compact duration string such as `"4h 7m"`, `"4h7m"`, `"45m"`, `"2h"`,
/// or plain minutes `"247"` into seconds.
pub fn parse_duration_hm(input: &str) -> Option<u64> {
    let trimmed = input.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return None;
    }
    // Pure integer -> treat as minutes
    if let Ok(mins) = trimmed.parse::<u64>() {
        return Some(mins * 60);
    }

    let mut total_secs: u64 = 0;
    let mut matched = false;
    let mut num_buf = String::new();
    for ch in trimmed.chars() {
        if ch.is_ascii_digit() {
            num_buf.push(ch);
        } else if ch == 'h' || ch == 'm' || ch == 's' {
            let val = num_buf.parse::<u64>().ok()?;
            num_buf.clear();
            matched = true;
            match ch {
                'h' => total_secs += val * 3600,
                'm' => total_secs += val * 60,
                's' => total_secs += val,
                _ => {}
            }
        } else if ch.is_ascii_whitespace() {
            continue;
        } else {
            return None;
        }
    }
    if !num_buf.is_empty() {
        return None;
    }
    if matched { Some(total_secs) } else { None }
}

/// Pins the Antigravity rolling window start so that it resets in `resets_in_secs`.
pub fn pin_agy_window_resets_in(
    data_dir: &Path,
    resets_in_secs: u64,
    agy_hours: u64,
) -> io::Result<DateTime<Utc>> {
    let mut windows = load_quota_windows(data_dir);
    let now = Utc::now();
    let window_secs = agy_hours.max(1) * 3600;
    let clamped_rem = resets_in_secs.min(window_secs);
    let elapsed_secs = window_secs.saturating_sub(clamped_rem);
    let anchor = now - Duration::seconds(elapsed_secs as i64);
    windows.agy_window_start = Some(anchor.to_rfc3339());
    windows.agy_window_pinned = true;
    save_quota_windows(data_dir, &windows)?;
    Ok(anchor)
}

/// Returns the pinned Antigravity window start if active and not yet expired.
pub fn get_pinned_agy_window_start(
    data_dir: &Path,
    agy_hours: u64,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let windows = load_quota_windows(data_dir);
    if !windows.agy_window_pinned {
        return None;
    }
    let start = parse_window_start(&windows.agy_window_start)?;
    let end = start + Duration::hours(agy_hours.max(1) as i64);
    if now < end {
        Some(start)
    } else {
        None
    }
}
