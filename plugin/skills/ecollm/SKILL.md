---
name: ecollm
description: Manage EcoLLM Token Saver — view token savings stats, retrieve raw uncompressed command outputs, switch compression profiles, inspect Antigravity quota gauge, and diagnose hook health.
---

# EcoLLM Token Saver

EcoLLM transparently compresses noisy terminal outputs via `PreToolUse`, displays zero-token savings/context notices via `PreInvocation`, and exposes the `ecollm` MCP server (`ecollm_gauge`) for real-time Antigravity quota and savings telemetry.

## Commands

- **View token savings**:
  - `ecollm stats` (add `--json` or `--conversation <id>`)

- **Retrieve full uncompressed output** (when a compressed result shows `raw: ecollm raw <id>`):
  - `ecollm raw <id>` (or `ecollm raw --list`)

- **Switch compression profile**:
  - `ecollm mode aggressive` (default) | `balanced` | `passthrough`

- **Quota Gauge & Calibration**:
  - `ecollm gauge` (add `--json`)
  - `ecollm gauge set --agy-quota <tokens> --agy-window-hours <hours>`
  - `ecollm gauge calibrate --remaining <pct> --resets-in "<dur>"` (or `--preset tokens|free|pro|ultra`)

- **Health check**:
  - `ecollm doctor` (add `--e2e --json` for read-only end-to-end verification)
