# Changelog

## v0.2.0-alpha.1 (2026-12-28)

Focused Antigravity Token Saver release — streamlines EcoLLM to concentrate 100% on aggressive Antigravity token savings.

### Highlights

- **Antigravity-Only Architecture (`docs/ADR-0006-antigravity-focused-compression.md`)**:
  - Removed legacy external-agent delegation modules, CLI subcommands, and MCP tools.
  - Simplified the MCP server (`ecollm`) to `ecollm_gauge` / `ecollm_gauge_data`.
  - Legacy `config.json` files with unknown keys continue to deserialize cleanly (`#[serde(default)]`).
- **Aggressive Profile by Default (`Profile::Aggressive`)**:
  - `aggressive` is now the default compression profile for new configs.
  - Expanded terminal compression filters for PowerShell (`sls` / `Select-String`, `Get-ChildItem`) and build/package tools (`cargo doc`, `npm audit`, `pnpm audit`, `mvn`, `gradle`), stripping extra build progress chatter in `aggressive` mode while always preserving errors, failing tests, and stacktraces.
- **Antigravity-Only Cockpit UI & IDE Status Bar**:
  - Simplified `ui/` and `ide-extension/` to a single Antigravity speedometer, savings/autonomy KPIs, sparkline, filter effectiveness, and quota calibration.

## v0.1.0-alpha.1 (2026-12-10)

First executable alpha release of **EcoLLM** — Token Saver CLI and Antigravity Plugin.

### Highlights

- **Antigravity Plugin & Lifecycle Hooks (`PreToolUse`, `PreInvocation`)**:
  - Transparently compresses `run_command` outputs via `ecollm exec` with sub-5ms Rust hook execution.
  - Emits zero-token inline savings milestones and context budget warnings (`/compact` at 60%/80%) via `metadata.user_markdown`.
- **Smart Compression Profiles (`balanced`, `aggressive`, `passthrough`)**:
  - Specialized filters for `git`, test runners (`cargo test`, `pytest`, `jest`, `vitest`, `go test`, `dotnet test`), builds/package managers, filesystem/search (`rg`, `grep`, `ls`, `dir`), and ANSI/progress noise.
  - Preserves compiler errors, failing tests, and stacktraces; caches full uncompressed logs on demand (`ecollm raw <id>`) and tracks savings (`ecollm stats`).
- **Self-Installing Distribution (`ecollm init`)**:
  - Embeds the entire plugin bundle (`include_str!`), writes OS-specific `hooks.json` and `mcp_config.json`, initializes `config.json`, registers `PATH`, and verifies health with `ecollm doctor`.
  - Thin portable wrapper scripts in `scripts/install.ps1` and `scripts/install.sh`.
- **Always-ON Rules & Bundled `auto-capture` Skill**:
  - Enforces token-efficient reading and Always-ON EcoLLM policy in `plugin/rules/AGENTS.md`.
  - Includes `plugin/skills/auto-capture/SKILL.md` for continuous Skill/Hook/Rule capture (`/learn` + `/grill-me` style).
- **Architecture Governance**:
  - Documented in `docs/ADR-0001-architecture.md`.
