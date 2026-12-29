# ADR-0002: Effectiveness, Real Telemetry Accuracy & Unified Cockpit

- **Status:** Accepted
- **Date:** 2026-12-22
- **Supersedes / Extends:** [ADR-0001](ADR-0001-architecture.md)

## Context

After initial production usage of EcoLLM v0.1, structural gaps surfaced:

1. **Telemetry accuracy drift:** Antigravity usage was estimated via `transcript.jsonl.len() / 4` across all conversations touched on the current calendar day, inflating totals with JSON metadata and mixing calendar-day totals with 5-hour rolling quota windows.
2. **Command classification & filter coverage:** `classify_command` inspected only the first segment before `;`/`|`/`&`, misclassifying compound commands (`cd ...; cargo test`, `$env:...; git status`) as `Generic`, and lacked dedicated filters for DevOps (`docker`, `kubectl`, `gh`, `helm`, `terraform`) and linters (`clippy`, `eslint`, `ruff`, `mypy`, `biome`).
3. **Widget duplication and passive UX:** `ui/src/main.ts` (MCP App) and `ide-extension/src/extension.ts` (IDE Webview) duplicated `GaugeSnapshot` types, formatters, and HTML/SVG markup, causing feature drift and lacking actionable signals (burn-rate, ETA, filter effectiveness, sparkline).

## Decisions

### 1. Modular Rust Core (`feat/core-modular-accuracy`)
- Split `src/metrics.rs` into `src/metrics/` (`mod.rs`, `store.rs`, `transcript.rs`, `window.rs`, `gauge.rs`).
- Replaced `file_len / 4` with an incremental byte-offset JSONL parser (`transcript_cache.json`) reading exact `PLANNER_RESPONSE` token fields (`input_tokens`, `output_tokens`, `cache_read_tokens`, `model`, `created_at`) strictly within the rolling 5-hour window, with content-only fallback for legacy transcripts.
- Extended `GaugeSnapshot` **additively** with `window`, `burn_rate`, `sparkline`, `filter_effectiveness`, and `recent_commands`.

### 2. Multi-Segment Filters
- Upgraded `src/filters/mod.rs` to a quote-aware multi-segment classifier, added `devops.rs` and `lint.rs` filters, and introduced golden effectiveness/signal-retention benchmarks in `src/filters/benchmarks.rs`.

### 3. Single-Source Unified Cockpit UI (`feat/unified-cockpit-widgets`)
- Extracted `ui/src/cockpit.ts` as the single source of truth for both the MCP App (`ui/src/main.ts` -> `ui/dist/gauge.html`) and the Antigravity IDE Extension Webview (`ui/src/webview.ts` -> generated `ide-extension/src/cockpitHtml.ts`).
- Evolved the widget into a 3-tab actionable Cockpit (**Overview** | **Efetividade** | **Controles**) with 5h rolling reset countdowns, burn-rate & ETA, 5h sparkline, filter effectiveness bars, and recent commands.

## Consequences
- Zero drift between MCP App and IDE Extension Webview: both compile from `ui/src/cockpit.ts` via `ui/build.mjs`.
- Antigravity token accounting reflects real API usage (`PLANNER_RESPONSE`) in sub-millisecond incremental polls.
