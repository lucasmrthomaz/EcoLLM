# ADR-0001: Discontinue OpenCode Integration and Focus on Aggressive Antigravity Token Savings

- **Date:** 2026-12-28
- **Status:** Accepted
- **Version:** `0.2.0-alpha.1`

## Context

EcoLLM previously combined Antigravity terminal output compression and quota telemetry with an OpenCode-First delegation overlay (`ecollm-opencode` MCP server, `ecollm delegate`, `ecollm opencode`, handoff ledger, `write_file`/`edit_file` delegation guardrails, and dual Antigravity/OpenCode speedometers in the Cockpit UI and IDE extension).

Maintaining the OpenCode overlay introduced configuration, hook enforcement, and UI complexity that distracted from the core goal: aggressively minimizing Antigravity token consumption directly inside Antigravity workflows.

## Decision

1. **Discontinue OpenCode integration for now** by removing `src/opencode/`, `src/handoff.rs`, the `delegate` and `opencode` CLI subcommands, the `opencode_*` MCP tools, `write_file`/`edit_file` delegation guardrails, and all OpenCode telemetry/UI surfaces. (The full prior implementation remains preserved in Git history if needed in the future.)
2. **Make `aggressive` the default compression profile** (`Profile::Aggressive`), tightening head/tail and deduplication budgets while preserving all errors, failing tests, compiler diagnostics, stacktraces, and exit codes.
3. **Expand terminal compression filters** for high-noise developer commands (including PowerShell `Get-ChildItem`/`Select-String`/`Get-Content` and common CLIs like `gh`, `docker`, `kubectl`, `terraform`, `dotnet`, `mvn`, `gradle`, `npm audit`, `cargo doc`).
4. **Simplify the MCP server (`ecollm`), Cockpit UI, and IDE Status Bar Extension** to focus 100% on Antigravity quota, burn rate, savings, and filter effectiveness.

## Consequences

- Existing `config.json` files containing legacy OpenCode keys continue to deserialize cleanly thanks to `#[serde(default)]`.
- `PreToolUse` hooks only intercept `run_command` (no longer blocking `write_file`/`edit_file`).
- All token savings and quota telemetry are single-mindedly focused on Antigravity.
