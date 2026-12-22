# EcoLLM — Token Saver for Antigravity

1st of all, you need installed OpenCode to extension/plugin works correctly.

EcoLLM is a high-performance Rust CLI and Antigravity Plugin that reduces LLM token consumption by transparently compressing noisy terminal outputs, preserving errors/stacktraces, caching raw outputs for on-demand inspection, and providing zero-token inline telemetry.

## Features

- **Transparent Terminal Compression (`PreToolUse`)**: Intercepts `run_command` calls and compresses `git`, test runners (`cargo test`, `pytest`, `jest`, `vitest`, `go test`, `dotnet test`), builds/package managers (`cargo`, `npm`, `pnpm`, `yarn`, `bun`, `pip`, `uv`, `tsc`, `go`), filesystem/search (`ls`, `dir`, `tree`, `rg`, `grep`, `find`), and generic command outputs.
- **Safety First**: Preserves compiler errors, failing tests, assertion diffs, and stacktraces. Stores every compressed command's raw output in local cache (`ecollm raw <id>`).
- **Zero-Token Inline Telemetry (`PreInvocation`)**: Surfaces token savings milestones and context budget warnings (`/compact` suggestions) via `metadata.user_markdown` without consuming model context.
- **Lean Context Rules & Bundled Skills**: Includes `rules/AGENTS.md` (Always-ON policy), `skills/ecollm/SKILL.md`, and `skills/auto-capture/SKILL.md` (continuous Skill/Hook capture in `/learn` + `/grill-me` style).
- **OpenCode-First Overlay (v2.5.1+ Native)**: Auto-selects the highest installed OpenCode semver (avoiding stale PATH shims), connects to the native v2 background service (`opencode service`, auto-started on `ecollm init`) or `--server` (with v1 fallback), and exposes `ecollm-opencode` MCP tools (`opencode_status`, `opencode_run`, `opencode_configure`) + CLI (`ecollm delegate`, `ecollm opencode ...`). Supports `--worktree` isolation, `--archived` (default `false` so delegated sessions stay visible in OpenCode UI), `--fork`, `-f/--file`, `fast`/`default`/`deep` model routing (`provider/model#variant`), an OpenCode-First `PreToolUse` guardrail (`--enforce-delegation`, `--direct-edit-limit 0` by default; Antigravity orchestrates and falls back only on token/quota exhaustion or explicit user request), and zero-token `PreInvocation` delegation badges.
- **Bidirectional Context Handoff Ledger & Lossless NDJSON Return**: Delegations pass `context`, `constraints`, and `expected_outputs` (CLI `ecollm delegate --context/--constraint/--expected`, MCP `opencode_run`) into a per-workspace ledger at `<data_dir>/handoff/<hash>.json`, so later turns reuse decisions and merged pinned constraints without repeating work. Returns stay lossless: the NDJSON parser extracts assistant text, tool actions, files touched, commands, and errors; long outputs use Head + Tail + Section Index preservation (up to 12,000 chars, a heading index for the omitted middle) instead of tail-only truncation; full structured logs land in the raw cache (`ecollm raw <id>`); and stale saved sessions auto-recover once with a fresh session seeded by the ledger. Inspect or clear via `ecollm opencode handoff [--clear]` or `opencode_status` / `opencode_configure` (`clear_handoff`, `inject_handoff_context`).
- **EcoLLM Gauge (MCP App, Chip + Popover)**: Inline compact chip (`ecollm_gauge` / `ui://ecollm/gauge.html`) that expands into a popover with dual speedometers — Antigravity real usage (`transcript.jsonl`) vs. configurable `daily_quota_tokens`, and OpenCode real usage (`opencode stats --json`) vs. an optional OC quota (`0` = Free) — plus a combined offload bar, settings, and zero-token 5s refresh.
- **EcoLLM Status Bar IDE Extension (`ide-extension/`)**: Native Antigravity IDE / VS Code status bar chip (`AGY % · OC % · +saved`), rich hover popup (`MarkdownString`), QuickPick actions (refresh, profile, OpenCode toggle, quotas), and a detailed dual-speedometer webview panel. Packaged as `ecollm-statusbar.vsix` and installed automatically by `ecollm init` via `antigravity-ide --install-extension` (best effort; skipped if the CLI is absent). The inline MCP App chip remains available inside chat.
- **Self-Installing & Portable**: `ecollm init` embeds the entire plugin bundle (`include_str!`) plus the IDE VSIX (`include_bytes!`), initializes `config.json`, writes `mcp_config.json`, registers `PATH`, installs the status bar extension, and runs `ecollm doctor` — zero hardcoded paths.

## Quick Install

### Windows (PowerShell)
```powershell
.\scripts\install.ps1
```

### Linux / macOS
```bash
./scripts/install.sh
```

### Standalone Binary Setup (any machine)
```bash
ecollm init                   # Installs plugin + auto-capture + config + PATH + doctor
ecollm init --profile balanced --no-path
ecollm init --uninstall
```

## CLI Usage

```bash
ecollm stats                  # View token savings summary
ecollm raw <id>               # Retrieve full uncompressed output
ecollm mode <balanced|aggressive|passthrough>
ecollm doctor                 # Verify plugin & hook health
```
