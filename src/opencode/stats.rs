use crate::config::Config;
use crate::opencode::client::{build_opencode_command, detect_opencode_with_override};
use crate::opencode::{OpenCodeModelUsage, OpenCodeTodayStats};
use serde_json::Value;
use std::env;

fn as_usize(v: &Value, key: &str) -> usize {
    v.get(key).and_then(|x| x.as_u64()).unwrap_or(0) as usize
}

fn as_f64(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(|x| x.as_f64()).unwrap_or(0.0)
}

type TokenBundle = (usize, usize, usize, usize, usize);
const ZERO_TOKENS: TokenBundle = (0, 0, 0, 0, 0);

/// Reads the v2.5.1 nested schema: `{ "input", "output", "reasoning", "cache": { "read", "write" } }`.
fn read_nested_tokens(v: &Value) -> Option<TokenBundle> {
    let tokens = v.get("tokens")?;
    if !tokens.is_object() {
        return None;
    }
    let cache = tokens.get("cache");
    Some((
        as_usize(tokens, "input"),
        as_usize(tokens, "output"),
        as_usize(tokens, "reasoning"),
        cache.map(|c| as_usize(c, "read")).unwrap_or(0),
        cache.map(|c| as_usize(c, "write")).unwrap_or(0),
    ))
}

/// Flat fallback (`inputTokens` / `input_tokens` / `cacheReadTokens` ...).
fn read_flat_tokens(v: &Value) -> TokenBundle {
    (
        as_usize(v, "inputTokens").saturating_add(as_usize(v, "input_tokens")),
        as_usize(v, "outputTokens").saturating_add(as_usize(v, "output_tokens")),
        as_usize(v, "reasoningTokens").saturating_add(as_usize(v, "reasoning_tokens")),
        as_usize(v, "cacheReadTokens")
            .saturating_add(as_usize(v, "cache_read_tokens"))
            .saturating_add(as_usize(v, "cacheRead")),
        as_usize(v, "cacheWriteTokens")
            .saturating_add(as_usize(v, "cache_write_tokens"))
            .saturating_add(as_usize(v, "cacheWrite")),
    )
}

fn read_tokens(v: &Value) -> TokenBundle {
    read_nested_tokens(v).unwrap_or_else(|| read_flat_tokens(v))
}

pub fn parse_opencode_stats_json(raw: &str) -> OpenCodeTodayStats {
    let mut out = OpenCodeTodayStats::default();
    let Ok(val) = serde_json::from_str::<Value>(raw) else {
        return out;
    };

    let totals = val.get("totals").unwrap_or(&val);

    out.sessions = as_usize(totals, "sessions").max(as_usize(&val, "sessions"));
    out.prompts = as_usize(totals, "prompts").max(as_usize(&val, "prompts"));
    out.steps = as_usize(totals, "steps").max(as_usize(&val, "steps"));

    let nested = read_nested_tokens(totals).or_else(|| read_nested_tokens(&val));
    let flat = {
        let a = read_flat_tokens(totals);
        if a != ZERO_TOKENS {
            a
        } else {
            read_flat_tokens(&val)
        }
    };
    let (input_tokens, output_tokens, reasoning_tokens, cache_read_tokens, cache_write_tokens) =
        nested.unwrap_or(flat);
    let has_top_tokens = nested.is_some() || flat != ZERO_TOKENS;

    out.input_tokens = input_tokens;
    out.output_tokens = output_tokens;
    out.reasoning_tokens = reasoning_tokens;
    out.cache_read_tokens = cache_read_tokens;
    out.cache_write_tokens = cache_write_tokens;
    out.cost = if totals.get("cost").is_some() {
        as_f64(totals, "cost")
    } else {
        as_f64(&val, "cost")
    };

    if let Some(models) = val.get("models").and_then(|m| m.as_array()) {
        for m in models {
            let model = m.get("model");
            let id = model
                .and_then(|x| x.get("id"))
                .or_else(|| m.get("id"))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let provider_id = model
                .and_then(|x| x.get("providerID").or_else(|| x.get("providerId")))
                .or_else(|| m.get("providerID").or_else(|| m.get("providerId")))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let (mi, mo, mr, mcr, _mcw) = read_tokens(m);
            let usage = OpenCodeModelUsage {
                id,
                provider_id,
                steps: as_usize(m, "steps"),
                input_tokens: mi,
                output_tokens: mo,
                reasoning_tokens: mr,
                cache_read_tokens: mcr,
                cost: as_f64(m, "cost"),
            };
            if !has_top_tokens {
                out.input_tokens = out.input_tokens.saturating_add(usage.input_tokens);
                out.output_tokens = out.output_tokens.saturating_add(usage.output_tokens);
                out.reasoning_tokens = out.reasoning_tokens.saturating_add(usage.reasoning_tokens);
                out.cache_read_tokens = out.cache_read_tokens.saturating_add(usage.cache_read_tokens);
                out.cost += usage.cost;
            }
            out.models.push(usage);
        }
        if out.steps == 0 {
            out.steps = out.models.iter().map(|m| m.steps).sum();
        }
    }

    out.total_active_tokens = out
        .input_tokens
        .saturating_add(out.output_tokens)
        .saturating_add(out.reasoning_tokens);
    out.available = true;
    out
}

#[allow(dead_code)]
pub fn fetch_today_stats(cfg: &Config) -> OpenCodeTodayStats {
    fetch_today_stats_detailed(cfg).0
}

pub fn fetch_today_stats_detailed(cfg: &Config) -> (OpenCodeTodayStats, Option<String>) {
    let env_override = env::var("ECOLLM_OPENCODE_BIN").ok();
    fetch_today_stats_detailed_with_override(cfg, env_override.as_deref())
}

pub fn fetch_today_stats_detailed_with_override(
    cfg: &Config,
    bin_override: Option<&str>,
) -> (OpenCodeTodayStats, Option<String>) {
    let Some(detected) = detect_opencode_with_override(cfg, bin_override) else {
        let warn = if cfg.opencode.enabled {
            Some("OpenCode binary not found".to_string())
        } else {
            None
        };
        return (OpenCodeTodayStats::default(), warn);
    };
    let args = vec![
        "stats".to_string(),
        "--days".to_string(),
        "0".to_string(),
        "--cost".to_string(),
        "--models".to_string(),
        "--json".to_string(),
    ];
    let output = build_opencode_command(&detected.path, &args).output();
    let out = match output {
        Ok(o) => o,
        Err(e) => {
            return (
                OpenCodeTodayStats::default(),
                Some(format!("Failed to execute opencode stats --json: {e}")),
            );
        }
    };
    if !out.status.success() {
        let code = out.status.code().unwrap_or(1);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let detail = if !stderr.trim().is_empty() {
            stderr.trim()
        } else {
            stdout.trim()
        };
        let snippet: String = detail.chars().take(160).collect();
        let warn = if snippet.is_empty() {
            format!("opencode stats --json exited with status {code}")
        } else {
            format!("opencode stats --json exited with status {code}: {snippet}")
        };
        return (OpenCodeTodayStats::default(), Some(warn));
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (
            OpenCodeTodayStats::default(),
            Some("opencode stats --json returned empty stdout".to_string()),
        );
    }
    let parsed = parse_opencode_stats_json(trimmed);
    if !parsed.available {
        return (
            parsed,
            Some("opencode stats --json returned invalid JSON".to_string()),
        );
    }
    (parsed, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_ID: AtomicU64 = AtomicU64::new(1);

    fn unique_tmp_dir(prefix: &str) -> std::path::PathBuf {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!("{prefix}_{}_{}", std::process::id(), id));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_mock_opencode_script(dir: &std::path::Path, name: &str, body_lines: &[&str]) -> String {
        #[cfg(windows)]
        {
            let path = dir.join(format!("{name}.cmd"));
            let mut content = String::from("@echo off\r\n");
            for line in body_lines {
                content.push_str(line);
                content.push_str("\r\n");
            }
            fs::write(&path, content).unwrap();
            path.to_string_lossy().to_string()
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = dir.join(format!("{name}.sh"));
            let mut content = String::from("#!/bin/sh\n");
            for line in body_lines {
                content.push_str(line);
                content.push('\n');
            }
            fs::write(&path, content).unwrap();
            let mut perms = fs::metadata(&path).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&path, perms).unwrap();
            path.to_string_lossy().to_string()
        }
    }

    #[test]
    fn fetch_today_stats_detailed_handles_missing_invalid_exit_and_valid_json() {
        let tmp = unique_tmp_dir("ecollm_oc_stats_test");
        let cfg = Config::default();

        // 1. Missing binary while enabled -> warning
        let (st, warn) = fetch_today_stats_detailed_with_override(&cfg, Some("none"));
        assert!(!st.available);
        assert!(warn.as_deref().unwrap_or("").contains("not found"));

        // 2. Non-zero exit -> warning with exit status
        #[cfg(windows)]
        let fail_script = write_mock_opencode_script(
            &tmp,
            "oc_fail",
            &[
                "if \"%1\"==\"--version\" (echo opencode v2.5.1& exit /b 0)",
                "echo simulated stats failure 1>&2",
                "exit /b 1",
            ],
        );
        #[cfg(not(windows))]
        let fail_script = write_mock_opencode_script(
            &tmp,
            "oc_fail",
            &[
                "if [ \"$1\" = \"--version\" ]; then echo 'opencode v2.5.1'; exit 0; fi",
                "echo 'simulated stats failure' >&2",
                "exit 1",
            ],
        );
        let (st_fail, warn_fail) =
            fetch_today_stats_detailed_with_override(&cfg, Some(&fail_script));
        assert!(!st_fail.available);
        let wf = warn_fail.expect("expected warning on non-zero exit");
        assert!(wf.contains("exited with status 1"), "wf={wf}");

        // 3. Invalid JSON -> warning without panic
        #[cfg(windows)]
        let bad_json_script = write_mock_opencode_script(
            &tmp,
            "oc_bad_json",
            &[
                "if \"%1\"==\"--version\" (echo opencode v2.5.1& exit /b 0)",
                "echo {corrupt_json",
                "exit /b 0",
            ],
        );
        #[cfg(not(windows))]
        let bad_json_script = write_mock_opencode_script(
            &tmp,
            "oc_bad_json",
            &[
                "if [ \"$1\" = \"--version\" ]; then echo 'opencode v2.5.1'; exit 0; fi",
                "echo '{corrupt_json'",
                "exit 0",
            ],
        );
        let (st_bad, warn_bad) =
            fetch_today_stats_detailed_with_override(&cfg, Some(&bad_json_script));
        assert!(!st_bad.available);
        assert!(warn_bad
            .as_deref()
            .unwrap_or("")
            .contains("invalid JSON"));

        // 4. Valid JSON -> available=true, no warning
        #[cfg(windows)]
        let ok_script = write_mock_opencode_script(
            &tmp,
            "oc_ok",
            &[
                "if \"%1\"==\"--version\" (echo opencode v2.5.1& exit /b 0)",
                "echo {\"sessions\":2,\"prompts\":5,\"steps\":8,\"cost\":0.42,\"tokens\":{\"input\":1000,\"output\":500,\"reasoning\":100,\"cache\":{\"read\":200,\"write\":50}},\"models\":[]}",
                "exit /b 0",
            ],
        );
        #[cfg(not(windows))]
        let ok_script = write_mock_opencode_script(
            &tmp,
            "oc_ok",
            &[
                "if [ \"$1\" = \"--version\" ]; then echo 'opencode v2.5.1'; exit 0; fi",
                "echo '{\"sessions\":2,\"prompts\":5,\"steps\":8,\"cost\":0.42,\"tokens\":{\"input\":1000,\"output\":500,\"reasoning\":100,\"cache\":{\"read\":200,\"write\":50}},\"models\":[]}'",
                "exit 0",
            ],
        );
        let (st_ok, warn_ok) = fetch_today_stats_detailed_with_override(&cfg, Some(&ok_script));
        assert!(st_ok.available);
        assert!(warn_ok.is_none());
        assert_eq!(st_ok.total_active_tokens, 1600);

        let _ = fs::remove_dir_all(&tmp);
    }
}
