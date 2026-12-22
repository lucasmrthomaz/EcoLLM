# ADR-0003: Antigravity Quota Calibration, Token-Only Mode & Unified Data Directory

- **Status:** Accepted
- **Date:** 2026-12-22
- **Extends:** [ADR-0002](ADR-0002-effectiveness-accuracy-cockpit.md)

## Context

Real-world validation against Antigravity IDE's **View Usage** popup (Google AI Pro plan) revealed three accuracy and UX discrepancies in the EcoLLM Cockpit:

1. **Arbitrary `500k` local quota ceiling vs. server-side quota:** Antigravity does not persist server-side remaining quota percentages (5h/weekly, split by Gemini vs. Claude/GPT families and subscription tier) in local transcripts. Dividing exact `PLANNER_RESPONSE` token counts (~993k active tokens in 5h) by the default `daily_quota_tokens = 500_000` clamped the gauge to `0% remaining (red)` while the IDE showed `82% left` (implying an effective ~5.5M token 5h ceiling on Google AI Pro). Moreover, the header pill `telemetria: exata` conflated exact token counting with official quota telemetry.
2. **Rolling window reset drift:** Anchoring `agy_window_start` to the earliest local transcript event inside the last 5h caused the countdown (`3h 20m`) to drift from the server-side reset cycle (`4h 7m`), and `update_window` would snap any manual anchor back to older local events.
3. **Data directory split-brain (`PLUGIN_DATA` vs. `%LOCALAPPDATA%\ecollm`):** Antigravity executes the plugin MCP server and hooks with `PLUGIN_DATA` pointing to `~/.gemini/antigravity/plugin_data/ecollm`, while the IDE StatusBar extension and standalone CLI fell back to `%LOCALAPPDATA%\ecollm`. This caused stale `oc: disabled` status, missing 429 cooldown banners, and divergent token savings totals.

## Decisions

1. **Unified portable `resolve_data_dir()` (`src/config.rs`):** When neither `ECOLLM_DATA_DIR` nor `PLUGIN_DATA` is explicitly set, prefer `$USERPROFILE/.gemini/antigravity/plugin_data/ecollm` (Windows) or `$HOME/.gemini/antigravity/plugin_data/ecollm` (POSIX) if that directory exists, falling back to OS local app data otherwise.
2. **Pinned window calibration (`src/metrics/window.rs`, `src/metrics/transcript.rs`):**
   - Added `agy_window_pinned: bool` to `QuotaWindows`, `parse_duration_hm`, `pin_agy_window_resets_in`, and `get_pinned_agy_window_start`.
   - While a pinned window is active (not expired), `update_window` preserves the calibrated anchor and `scan_antigravity_transcripts_window_since` scopes active token aggregation to the pinned cycle start.
3. **Quota calibration, plan presets & token-only mode (`src/metrics/gauge.rs`, `src/main.rs`, `src/mcp.rs`):**
   - Added `agy_quota_calibrated: bool` to `Config` and `GaugeSnapshot` (additive, backward-compatible).
   - Enabled `daily_quota_tokens = 0` (`zone = "tokens"`) as a first-class token-only mode without false red quota alarms.
   - Added `ecollm gauge calibrate --remaining <pct> --resets-in <dur> --preset <tokens|free|pro|ultra>` and matching `ecollm_gauge_data` MCP parameters (`calibrate_agy_remaining_pct`, `calibrate_agy_resets_in`, `set_agy_preset`).
4. **Transparent Cockpit UI & IDE Extension (`ui/src/cockpit.ts`, `ide-extension/src/extension.ts`):**
   - Separated token telemetry from quota mode in the header pill (`tokens: exatos · cota: calibrada | estimada | modo: tokens`).
   - Added a **Calibrar Antigravity com "View Usage" da IDE** panel + quick plan presets (`Só tokens`, `Free`, `AI Pro`, `AI Ultra`) in the **Controles** tab and in the IDE QuickPick menu.

## Consequences
- CLI, IDE extension, hooks, and MCP server share a single state directory with zero split-brain.
- Users can synchronize the Cockpit's percentage and reset countdown with Antigravity IDE's **View Usage** in one step, or run in honest token-only mode (`0`) without false `0% red` alerts.
