use crate::metrics::window::format_duration_hm;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CooldownState {
    pub active_until: String,
    pub reason: String,
    pub model: Option<String>,
    pub status_code: Option<u16>,
    pub retry_after_ms: Option<u64>,
    pub recorded_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OpenCodeHealthSnapshot {
    pub status: String, // "healthy" | "cooldown" | "disabled" | "unavailable"
    pub in_cooldown: bool,
    pub cooldown_remaining_secs: Option<u64>,
    pub cooldown_remaining_label: Option<String>,
    pub cooldown_reason: Option<String>,
    pub cooldown_model: Option<String>,
    pub cooldown_until: Option<String>,
}

impl OpenCodeHealthSnapshot {
    pub fn from_basic(enabled: bool, installed: bool) -> Self {
        let status = if !enabled {
            "disabled"
        } else if !installed {
            "unavailable"
        } else {
            "healthy"
        };
        Self {
            status: status.to_string(),
            ..Default::default()
        }
    }
}

pub fn cooldown_path(data_dir: &Path) -> PathBuf {
    data_dir.join("opencode_cooldown.json")
}

pub fn load_cooldown(data_dir: &Path) -> Option<CooldownState> {
    let raw = fs::read_to_string(cooldown_path(data_dir)).ok()?;
    serde_json::from_str::<CooldownState>(&raw).ok()
}

#[allow(dead_code)]
pub fn save_cooldown(data_dir: &Path, state: &CooldownState) -> io::Result<()> {
    fs::create_dir_all(data_dir)?;
    let json = serde_json::to_string_pretty(state)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    fs::write(cooldown_path(data_dir), json)
}

#[allow(dead_code)]
pub fn clear_cooldown(data_dir: &Path) -> io::Result<()> {
    let path = cooldown_path(data_dir);
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// Returns `(CooldownState, remaining_secs)` if a cooldown is currently active.
pub fn active_cooldown(data_dir: &Path) -> Option<(CooldownState, u64)> {
    let state = load_cooldown(data_dir)?;
    let until = DateTime::parse_from_rfc3339(&state.active_until)
        .ok()?
        .with_timezone(&Utc);
    let now = Utc::now();
    if until <= now {
        return None;
    }
    let rem = (until - now).num_seconds().max(0) as u64;
    if rem == 0 {
        return None;
    }
    Some((state, rem))
}

#[allow(dead_code)]
pub fn record_cooldown(
    data_dir: &Path,
    retry_after_ms: u64,
    reason: &str,
    model: Option<String>,
    status_code: Option<u16>,
) -> io::Result<CooldownState> {
    let now = Utc::now();
    let clamped_ms = retry_after_ms.clamp(30_000, 24 * 3600 * 1000);
    let until = now + Duration::milliseconds(clamped_ms as i64);
    let state = CooldownState {
        active_until: until.to_rfc3339(),
        reason: reason.to_string(),
        model,
        status_code,
        retry_after_ms: Some(clamped_ms),
        recorded_at: now.to_rfc3339(),
    };
    save_cooldown(data_dir, &state)?;
    Ok(state)
}

pub fn get_health_snapshot(
    data_dir: &Path,
    enabled: bool,
    installed: bool,
) -> OpenCodeHealthSnapshot {
    if !enabled {
        return OpenCodeHealthSnapshot::from_basic(false, installed);
    }
    if !installed {
        return OpenCodeHealthSnapshot::from_basic(true, false);
    }
    if let Some((state, rem_secs)) = active_cooldown(data_dir) {
        return OpenCodeHealthSnapshot {
            status: "cooldown".to_string(),
            in_cooldown: true,
            cooldown_remaining_secs: Some(rem_secs),
            cooldown_remaining_label: Some(format_duration_hm(rem_secs)),
            cooldown_reason: Some(state.reason),
            cooldown_model: state.model,
            cooldown_until: Some(state.active_until),
        };
    }
    OpenCodeHealthSnapshot::from_basic(true, true)
}

/// Inspects raw NDJSON / stderr from OpenCode for quota / rate-limit (429) errors.
/// Returns `Some((retry_after_ms, reason, status_code))` when detected.
#[allow(dead_code)]
pub fn detect_quota_error(raw: &str, errors: &[String]) -> Option<(u64, String, Option<u16>)> {
    const DEFAULT_COOLDOWN_MS: u64 = 15 * 60 * 1000; // 15m default if retryAfterMs omitted

    for line in raw.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let Some(err) = val.get("error") else {
            continue;
        };
        let status = err.get("status").and_then(|v| v.as_u64()).map(|n| n as u16);
        let err_type = err
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let msg = err
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let msg_lower = msg.to_ascii_lowercase();

        let is_quota = status == Some(429)
            || err_type.contains("free-limit")
            || err_type.contains("rate_limit")
            || err_type.contains("quota")
            || msg_lower.contains("free usage limit")
            || msg_lower.contains("rate limit")
            || msg_lower.contains("quota exceeded")
            || msg_lower.contains("too many requests");

        if is_quota {
            let retry_ms = err
                .get("retryAfterMs")
                .or_else(|| val.get("retryAfterMs"))
                .and_then(|v| v.as_u64())
                .unwrap_or(DEFAULT_COOLDOWN_MS);
            let reason = if !msg.is_empty() {
                msg
            } else {
                "OpenCode quota/rate limit reached (429)".to_string()
            };
            return Some((retry_ms, reason, status.or(Some(429))));
        }
    }

    // Fallback text check across extracted errors
    for e in errors {
        let lower = e.to_ascii_lowercase();
        if lower.contains("free usage limit")
            || lower.contains("rate limit")
            || lower.contains("quota exceeded")
            || lower.contains("429")
        {
            return Some((DEFAULT_COOLDOWN_MS, e.clone(), Some(429)));
        }
    }

    None
}
