use crate::config::Config;
use crate::opencode::client::{build_opencode_command, detect_opencode};
use crate::opencode::{OpenCodeModelUsage, OpenCodeTodayStats};
use serde_json::Value;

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

pub fn fetch_today_stats(cfg: &Config) -> OpenCodeTodayStats {
    let Some(detected) = detect_opencode(cfg) else {
        return OpenCodeTodayStats::default();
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
    let Ok(out) = output else {
        return OpenCodeTodayStats::default();
    };
    if !out.status.success() {
        return OpenCodeTodayStats::default();
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return OpenCodeTodayStats::default();
    }
    parse_opencode_stats_json(trimmed)
}
