# ADR-0002: Effectiveness, Real Telemetry Accuracy, OpenCode Resilience & Unified Cockpit

- **Status:** Accepted
- **Date:** 2026-12-22
- **Supersedes / Extends:** [ADR-0001](ADR-0001-architecture.md)

## Context

After initial production usage of EcoLLM v0.1, four structural gaps surfaced:

1. **Telemetry accuracy drift:** Antigravity usage was estimated via `transcript.jsonl.len() / 4` across all conversations touched on the current calendar day, inflating totals with JSON metadata and mixing calendar-day totals with 5-hour rolling quota windows.
2. **OpenCode-First deadlock on 429/quota exhaustion:** With `direct_edit_limit = 0`, hitting a `429 FreeUsageLimitError` in OpenCode left `PreToolUse` hooks blocking direct Antigravity edits until manual intervention (`ecollm opencode off`), while ignoring the real `retryAfterMs` returned by OpenCode.
3. **Command classification & filter coverage:** `classify_command` inspected only the first segment before `;`/`|`/`&`, misclassifying compound commands (`cd ...; cargo test`, `$env:...; git status`) as `Generic`, and lacked dedicated filters for DevOps (`docker`, `kubectl`, `gh`, `helm`, `terraform`) and linters (`clippy`, `eslint`, `ruff`, `mypy`, `biome`).
4. **Widget duplication and passive UX:** `ui/src/main.ts` (MCP App) and `ide-extension/src/extension.ts` (IDE Webview) duplicated `GaugeSnapshot` types, formatters, and HTML/SVG markup, causing feature drift and lacking actionable signals (burn-rate, ETA, 429 cooldown health, filter effectiveness, sparkline).

## Decisions

### 1. Modular Rust Core (PR 1 — `feat/core-modular-accuracy`)
- Split `src/opencode.rs` into `src/opencode/` (`mod.rs`, `client.rs`, `parser.rs`, `stats.rs`, `quota_guard.rs`, `router.rs`).
- Split `src/metrics.rs` into `src/metrics/` (`mod.rs`, `store.rs`, `transcript.rs`, `window.rs`, `gauge.rs`).
- Replaced `file_len / 4` with an incremental byte-offset JSONL parser (`transcript_cache.json`) reading exact `PLANNER_RESPONSE` token fields (`input_tokens`, `output_tokens`, `cache_read_tokens`, `model`, `created_at`) strictly within the rolling 5-hour window, with content-only fallback for legacy transcripts.
- Extended `GaugeSnapshot` **additively** (100% backward-compatible) with `window`, `burn_rate`, `sparkline`, `filter_effectiveness`, `recent_commands`, and `opencode_health`.

### 2. OpenCode Circuit-Breaker, Smart Routing & Multi-Segment Filters (PR 2 — `feat/opencode-resilience-filters`)
- Added `opencode_cooldown.json` persistence in `quota_guard.rs`: detects 429/quota errors, captures real `retryAfterMs`, retries configured `fallback_models` first, and trips cooldown only if all models fail.
- Updated `hooks.rs` (`PreToolUse` & `PreInvocation`) to automatically permit Antigravity direct edits during active cooldown and added `direct_edit_max_lines` (default `15`) to allow trivial single-file edits without heavy delegation overhead.
- Added CLI `ecollm opencode reset-cooldown`, `--direct-edit-max-lines`, `--fallback-models`, and MCP `ecollm_gauge_data` `reset_cooldown` / `reset_windows` controls.
- Upgraded `src/filters/mod.rs` to a quote-aware multi-segment classifier, added `devops.rs` and `lint.rs` filters, and introduced golden effectiveness/signal-retention benchmarks in `src/filters/benchmarks.rs`.

### 3. Single-Source Unified Cockpit UI (PR 3 — `feat/unified-cockpit-widgets`)
- Extracted `ui/src/cockpit.ts` as the single source of truth for both the MCP App (`ui/src/main.ts` -> `ui/dist/gauge.html`) and the Antigravity IDE Extension Webview (`ui/src/webview.ts` -> generated `ide-extension/src/cockpitHtml.ts`).
- Evolved the widget into a 3-tab actionable Cockpit (**Overview** | **Efetividade** | **Controles**) with 5h rolling reset countdowns, burn-rate & ETA, 5h sparkline, OpenCode 429 cooldown banner & one-click reset, filter effectiveness bars, and recent commands.
- Updated the IDE StatusBar & Hover Tooltip to surface active 429 cooldown alerts, exact telemetry status, and burn-rate ETA.

## Consequences
- Zero drift between MCP App and IDE Extension Webview: both compile from `ui/src/cockpit.ts` via `ui/build.mjs`.
- Antigravity token accounting reflects real API usage (`PLANNER_RESPONSE`) in sub-millisecond incremental polls.
- OpenCode quota exhaustion degrades gracefully to Antigravity without manual overrides or deadlocks.
