---
name: ecollm
description: Manage EcoLLM Token Saver — view token savings stats, retrieve raw uncompressed command outputs, switch compression profiles, and diagnose hook health.
---

# EcoLLM Token Saver

EcoLLM transparently compresses noisy terminal outputs via `PreToolUse` and displays zero-token savings/context notices via `PreInvocation`.

## Commands

- **View token savings**:
  - Windows: `& (Join-Path $env:USERPROFILE '.gemini\config\plugins\ecollm\bin\ecollm.exe') stats`
  - Unix: `"$HOME/.gemini/config/plugins/ecollm/bin/ecollm" stats`
  - Add `--json` for machine-readable output or `--conversation <id>` to filter.

- **Retrieve full uncompressed output** (when a compressed result shows `raw: ecollm raw <id>`):
  - Windows: `& (Join-Path $env:USERPROFILE '.gemini\config\plugins\ecollm\bin\ecollm.exe') raw <id>`
  - Unix: `"$HOME/.gemini/config/plugins/ecollm/bin/ecollm" raw <id>`
  - Pass `--list` to view recent cached IDs.

- **Switch compression profile**:
  - `ecollm mode balanced` (default: compresses noise, preserves all errors/stacktraces)
  - `ecollm mode aggressive` (maximum compression, tighter line budgets)
  - `ecollm mode passthrough` (disables compression without uninstalling)

- **Health check**:
  - `ecollm doctor`
