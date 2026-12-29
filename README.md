# EcoLLM — Token Saver for Antigravity

EcoLLM is a high-performance Rust CLI and Antigravity Plugin that aggressively reduces Antigravity LLM token consumption by transparently compressing noisy terminal outputs, preserving errors/stacktraces, caching raw outputs for on-demand inspection, and providing zero-token inline telemetry.

## Features

- **Transparent Terminal Compression (`PreToolUse`)**: Intercepts `run_command` calls and compresses `git`, test runners (`cargo test`, `pytest`, `jest`, `vitest`, `go test`, `dotnet test`), builds/package managers (`cargo`, `npm`, `pnpm`, `yarn`, `bun`, `pip`, `uv`, `tsc`, `go`, `dotnet`, `mvn`, `gradle`), DevOps CLIs (`gh`, `docker`, `kubectl`, `helm`, `terraform`), filesystem/search (`ls`, `dir`, `Get-ChildItem`, `tree`, `rg`, `grep`, `Select-String`, `sls`, `find`), and generic command outputs.
- **Aggressive by Default**: Defaults to the `aggressive` compression profile (with `balanced` and `passthrough` also available) to maximize Antigravity token savings while always preserving compiler errors, failing tests, assertion diffs, and stacktraces. Stores every compressed command's raw output in local cache (`ecollm raw <id>`).
- **Zero-Token Inline Telemetry (`PreInvocation`)**: Surfaces token savings milestones, quota fuel indicator, and context budget warnings (`/compact` suggestions) via `metadata.user_markdown` without consuming model context.
- **Lean Context Rules & Bundled Skills**: Includes `rules/AGENTS.md` (Always-ON policy), `skills/ecollm/SKILL.md`, and `skills/auto-capture/SKILL.md` (continuous Skill/Hook capture in `/learn` + `/grill-me` style).
- **EcoLLM Gauge (MCP App, Chip + Popover)**: Inline compact chip (`ecollm_gauge` / `ui://ecollm/gauge.html`) that expands into a popover with an Antigravity speedometer (`transcript.jsonl` vs. configurable/calibrated `daily_quota_tokens`), burn rate, sparkline, filter effectiveness breakdown, profile switcher, and zero-token refresh.
- **EcoLLM Status Bar IDE Extension (`ide-extension/`)**: Native Antigravity IDE / VS Code status bar chip (`AGY · +saved`), rich hover popup (`MarkdownString`), QuickPick actions (refresh, profile, AGY quota calibration), and a detailed Antigravity cockpit webview panel. Packaged as `ecollm-statusbar.vsix` and installed automatically by `ecollm init` via `antigravity-ide --install-extension` (best effort; skipped if the CLI is absent).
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
ecollm init --profile aggressive --no-path
ecollm init --uninstall
```

## CLI Usage

```bash
ecollm stats                  # View token savings summary
ecollm raw <id>               # Retrieve full uncompressed output
ecollm mode <aggressive|balanced|passthrough>
ecollm gauge                  # View Antigravity quota & savings snapshot
ecollm doctor                 # Verify plugin & hook health
```
