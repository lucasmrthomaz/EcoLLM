# EcoLLM — Token Saver for Antigravity

EcoLLM is a high-performance Rust CLI and Antigravity Plugin that reduces LLM token consumption by transparently compressing noisy terminal outputs, preserving errors/stacktraces, caching raw outputs for on-demand inspection, and providing zero-token inline telemetry.

## Features

- **Transparent Terminal Compression (`PreToolUse`)**: Intercepts `run_command` calls and compresses `git`, test runners (`cargo test`, `pytest`, `jest`, `vitest`, `go test`, `dotnet test`), builds/package managers (`cargo`, `npm`, `pnpm`, `yarn`, `bun`, `pip`, `uv`, `tsc`, `go`), filesystem/search (`ls`, `dir`, `tree`, `rg`, `grep`, `find`), and generic command outputs.
- **Safety First**: Preserves compiler errors, failing tests, assertion diffs, and stacktraces. Stores every compressed command's raw output in local cache (`ecollm raw <id>`).
- **Zero-Token Inline Telemetry (`PreInvocation`)**: Surfaces token savings milestones and context budget warnings (`/compact` suggestions) via `metadata.user_markdown` without consuming model context.
- **Lean Context Rules & Bundled Skills**: Includes `rules/AGENTS.md` (Always-ON policy), `skills/ecollm/SKILL.md`, and `skills/auto-capture/SKILL.md` (continuous Skill/Hook capture in `/learn` + `/grill-me` style).
- **OpenCode Overlay (90% Delegation)**: Detects a local OpenCode installation and exposes the `ecollm-opencode` MCP server (`opencode_status`, `opencode_run`, `opencode_configure`) + CLI (`ecollm delegate`, `ecollm opencode ...`). Uses localhost HTTP (`--attach` when `opencode serve` is running) with automatic fallback to `opencode run --format json`, returning compact summaries + `git status --short` so Antigravity stays a lightweight orchestrator.
- **Self-Installing & Portable**: `ecollm init` embeds the entire plugin bundle (`include_str!`), initializes `config.json`, writes `mcp_config.json`, registers `PATH`, and runs `ecollm doctor` — zero hardcoded paths.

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
