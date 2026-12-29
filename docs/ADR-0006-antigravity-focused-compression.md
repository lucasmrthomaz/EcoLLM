# ADR-0006: Streamline EcoLLM for Aggressive Antigravity Token Savings

- **Date:** 2026-12-28
- **Status:** Accepted
- **Version:** `0.2.0-alpha.1`

## Context

Maintaining external-agent delegation overlays, dual-engine telemetry, and `write_file`/`edit_file` guardrails added configuration and UI complexity that distracted from EcoLLM's core purpose: aggressively minimizing Antigravity token consumption directly inside Antigravity workflows.

## Decision

1. **Streamline to an Antigravity-only architecture** by removing external-agent delegation modules, subcommands, MCP tools, and `write_file`/`edit_file` guardrails.
2. **Make `aggressive` the default compression profile** (`Profile::Aggressive`), tightening head/tail and deduplication budgets while preserving all errors, failing tests, compiler diagnostics, stacktraces, and exit codes.
3. **Expand terminal compression filters** for high-noise developer commands (including PowerShell `Get-ChildItem`/`Select-String`/`sls` and common CLIs like `cargo doc`, `npm audit`, `pnpm audit`, `mvn`, `gradle`).
4. **Simplify the MCP server (`ecollm`), Cockpit UI, and IDE Status Bar Extension** to focus 100% on Antigravity quota, burn rate, savings, and filter effectiveness.

## Consequences

- Existing `config.json` files containing unknown legacy keys continue to deserialize cleanly thanks to `#[serde(default)]`.
- `PreToolUse` hooks only intercept `run_command`.
- All token savings and quota telemetry are single-mindedly focused on Antigravity.
