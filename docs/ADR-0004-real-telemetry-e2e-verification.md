# ADR-0004: Real Telemetry, Resilient Parsing, Two-Layer E2E Verification & Read-Only Live Doctor

- **Status:** Accepted
- **Date:** 2026-12-22
- **Extends:** [ADR-0003](ADR-0003-antigravity-quota-calibration-datadir.md)

## Context

Following [ADR-0003](ADR-0003-antigravity-quota-calibration-datadir.md), real-world verification revealed several remaining reliability, honesty, and testability gaps across `ecollm.exe`, `ui/`, and `ide-extension/`:

1. **Unverified default Antigravity quota ceiling (`500_000`):** Defaulting `Config::daily_quota_tokens` to `500_000` caused uncalibrated installations to display an invented percentage (`0% remaining`) derived from an arbitrary local cap instead of honest local token telemetry.
2. **UTF-8 and partial-line fragility in `transcript.jsonl` scanning:** Using `BufReader::read_line(&mut String)` stopped scanning on invalid UTF-8 bytes without advancing the byte offset, and could fail or miscount when Antigravity was concurrently appending a trailing partial line or when a line contained corrupted JSON.
3. **Lack of deterministic isolation & mocked-parser risk:** `detect_opencode()` fell back to system-wide binary discovery even when testing missing-OpenCode conditions, `antigravity_brain_dir()` had no test override, and `ide-extension/` lacked automated `@vscode/test-electron` Extension Host and Webview DOM tests executing the real `ecollm` binary.
4. **No non-mutating live diagnostic command:** Operators needed a read-only CLI check (`ecollm doctor --e2e`) capable of validating real local Antigravity transcripts, OpenCode stats/health (including active HTTP `429` cooldowns), deployed plugin/VSIX artifacts, and `GaugeSnapshot` serialization without mutating runtime state files.

## Decisions

1. **Honest Default Antigravity `"Tokens Reais"` Mode (`src/config.rs`, `src/metrics/gauge.rs`, `ui/src/cockpit.ts`, `ide-extension/src/extension.ts`):**
   - Changed `Config::default().daily_quota_tokens` to `0` (`agy_quota_calibrated = false`, `zone = "tokens"`, `agy_mode = "tokens_reais"`).
   - Without IDE calibration, the status bar and Cockpit render exact local token counts (`AGY <fmtTokens>`, `#zonePill = "Tokens Reais"`, `#agyRemain = <fmtTokens>`, no invented `%`, `#agyGhost` hidden).
   - When calibrated via Antigravity IDE's **View Usage** (`ecollm gauge calibrate --remaining <pct> --resets-in <dur>`), the UI explicitly distinguishes the calibrated quota percentage (`cota: calibrada`, `agy_mode = "calibrated"`) from exact local `PLANNER_RESPONSE` token counts (`tokens: exatos`).
   - Added additive fields `agy_mode`, `warnings`, and `errors` to `GaugeSnapshot`, plus strict precedence ordering for OpenCode status (`disabled` > `unavailable` > `cooldown 429` > `stats unavailable/invalid` > `healthy`).

2. **Byte-Buffered, UTF-8-Resilient `transcript.jsonl` Scanner (`src/metrics/transcript.rs`, `src/metrics/gauge.rs`):**
   - Replaced `read_line(&mut String)` with `BufReader::read_until(b'\n', &mut Vec<u8>)` + `String::from_utf8_lossy(&buf)` so invalid UTF-8 bytes never stall offset progression.
   - Complete lines terminating in `\n` that fail JSON parsing are safely skipped, advancing the byte offset and incrementing `skipped_corrupted_lines` (surfaced via `WindowMetrics::agy_skipped_corrupted_lines` and `GaugeSnapshot::warnings`).
   - Incomplete trailing lines lacking `\n` are deferred without error or incrementing `skipped_corrupted_lines` so concurrent writer flushes succeed on the next poll.
   - Added a `read_only` mode to transcript and window scanners so diagnostics never write `transcript_cache.json` or `quota_windows.json`.

3. **Strictly Read-Only `ecollm doctor --e2e` (`src/doctor.rs`, `src/main.rs`, `src/metrics/window.rs`, `src/metrics/gauge.rs`):**
   - Added `ecollm doctor --e2e [--json]`, backed by a parallel-safe `DoctorContext` (`data_dir`, `brain_dir`, `plugin_dir`, `ide_extensions_dir`, `opencode_bin_override`) and `run_doctor_e2e_with_context`.
   - Validates raw JSON files (`config.json`, `opencode_cooldown.json`, `quota_windows.json`) explicitly before running read-only AGY transcript scanning, OpenCode `stats --days 0 --cost --models --json` + health inspection, plugin/VSIX deployment verification, `GaugeSnapshot` roundtrip validation, and in-memory hook self-test.
   - Treats an active OpenCode `429` rate-limit cooldown (`in_cooldown == true`) as an expected operational state (`WARN` with remaining time/reason, exit code `0`), failing (`exit code 1`) only on corrupted state JSON, unparseable non-cooldown OpenCode stats, missing required artifacts, or unhandled errors.

4. **Two-Layer Real Verification Architecture (`ide-extension/test/`, `src/doctor.rs`):**
   - **Layer 1 (Deterministic Isolated E2E + Real Webview DOM):** Uses `@vscode/test-electron` to launch a real VS Code / Antigravity Extension Host loading compiled `ide-extension/dist/extension.js` and invoking the real compiled `ecollm` binary against real fixture files (`transcript.jsonl`, executable `opencode` fixture scripts, `opencode_cooldown.json`, `config.json`), alongside `jsdom` DOM assertions over `cockpitHtml.ts` fed by real `ecollm gauge --json` output across the full 6-scenario matrix:
     1. OpenCode OK (`opencode stats --json`)
     2. OpenCode in `429` cooldown
     3. OpenCode missing / invalid JSON
     4. Antigravity in `"Tokens Reais"` mode (`0`)
     5. Antigravity calibrated (`82%` / `4h 7m`)
     6. `transcript.jsonl` with partial trailing lines, corrupted JSON, and invalid UTF-8 bytes
   - **Layer 2 (Live Read-Only Verification):** `ecollm doctor --e2e` validates real local machine state end-to-end without side effects.

5. **100% Portable Path & Isolation Overrides (`src/config.rs`, `src/metrics/transcript.rs`, `src/opencode/client.rs`, `src/doctor.rs`):**
   - Introduced/standardized `ECOLLM_DATA_DIR`, `ECOLLM_AGY_BRAIN_DIR`, `ECOLLM_OPENCODE_BIN`, `ECOLLM_PLUGIN_DIR`, `ECOLLM_IDE_EXTENSIONS_DIR`, and `ECOLLM_TEST_BIN`.
   - All runtime code, test helpers, build scripts, and rules resolve paths dynamically via `$env:USERPROFILE` / `%USERPROFILE%` (Windows), `$HOME` / `os.homedir()` (POSIX), with zero hardcoded usernames.

## Consequences

- Uncalibrated users see honest token counts with zero false red quota percentages, while calibrated users see both their exact local token telemetry and IDE-aligned percentage/reset window.
- Extension Host tests, Webview DOM tests, and Rust integration tests run against real binaries and real parsers with zero mocked parsers.
- `ecollm doctor --e2e` provides a repeatable, non-mutating post-deploy smoke gate safe to run even during active OpenCode `429` cooldowns.
