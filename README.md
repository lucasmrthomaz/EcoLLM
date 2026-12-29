> **Language:** **English** | [Português (BR)](README.pt-BR.md)

# EcoLLM — Token Saver for Antigravity

EcoLLM is a high-performance Rust CLI and Antigravity Plugin that aggressively reduces Antigravity LLM token consumption by transparently compressing noisy terminal outputs, preserving errors/stacktraces, caching raw outputs for on-demand inspection, and providing zero-token inline telemetry.

## Features

- **Transparent Terminal Compression (`PreToolUse`)**: Intercepts `run_command` calls and compresses `git`, test runners (`cargo test`, `pytest`, `jest`, `vitest`, `go test`, `dotnet test`), builds/package managers (`cargo`, `npm`, `pnpm`, `yarn`, `bun`, `pip`, `uv`, `tsc`, `go`, `dotnet`, `mvn`, `gradle`), DevOps CLIs (`gh`, `docker`, `kubectl`, `helm`, `terraform`), filesystem/search (`ls`, `dir`, `Get-ChildItem`, `tree`, `rg`, `grep`, `Select-String`, `sls`, `find`), and generic command outputs.
- **Aggressive by Default**: Defaults to the `aggressive` compression profile (`balanced` and `passthrough` also available) to maximize Antigravity token savings while always preserving compiler errors, failing tests, assertion diffs, and stacktraces. Stores every compressed command's raw output in local cache (`ecollm raw <id>`).
- **Zero-Token Inline Telemetry (`PreInvocation`)**: Surfaces token savings milestones, quota fuel indicator, and context budget warnings (`/compact` suggestions) via `metadata.user_markdown` without consuming model context.
- **Lean Context Rules & Bundled Skills**: Includes `rules/AGENTS.md` (Always-ON policy), `skills/ecollm/SKILL.md`, and `skills/auto-capture/SKILL.md` (continuous Skill/Hook capture in `/learn` + `/grill-me` style).
- **EcoLLM Gauge (MCP App, Chip + Popover)**: Inline compact chip (`ecollm_gauge` / `ui://ecollm/gauge.html`) that expands into a popover with an Antigravity speedometer (`transcript.jsonl` vs. configurable/calibrated `daily_quota_tokens`), burn rate, sparkline, filter effectiveness breakdown, profile switcher, and zero-token refresh.
- **EcoLLM Status Bar IDE Extension (`ide-extension/`)**: Native Antigravity IDE / VS Code status bar chip (`AGY · +saved`), rich hover popup (`MarkdownString`), QuickPick actions (refresh, profile, AGY quota calibration), and a detailed Antigravity cockpit webview panel. Packaged as `ecollm-statusbar.vsix` and installed automatically by `ecollm init` via `antigravity-ide --install-extension` (best effort; skipped if the CLI is absent).
- **Self-Installing & Portable**: `ecollm init` embeds the entire plugin bundle (`include_str!`) plus the IDE VSIX (`include_bytes!`), initializes `config.json`, writes `mcp_config.json`, registers `PATH`, installs the status bar extension, and runs `ecollm doctor` — zero hardcoded paths.

---

## Quick Install (No Rust Required)

### Windows

#### Option A — Download ZIP & Double-Click (Easiest)
1. Download the repository ZIP from GitHub (**Code → Download ZIP**) and extract it.
2. Double-click **`install.bat`** in the extracted folder.
   - It uses the bundled prebuilt `dist/ecollm.exe` (no Rust/Cargo required) and bypasses PowerShell's `ExecutionPolicy` automatically.

#### Option B — PowerShell 1-Liner (via GitHub Releases)
```powershell
irm https://raw.githubusercontent.com/lucasmrthomaz/EcoLLM/main/scripts/install.ps1 | iex
```

#### Option C — Cloned Repository (PowerShell)
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\install.ps1
```

### Linux / macOS

#### Option A — 1-Liner (via GitHub Releases)
```bash
curl -fsSL https://raw.githubusercontent.com/lucasmrthomaz/EcoLLM/main/scripts/install.sh | bash
```

#### Option B — Cloned Repository
```bash
chmod +x ./scripts/install.sh
./scripts/install.sh
```

> **How Smart Auto works:** By default, `install.ps1` and `install.sh` use the local release binary if present (`target/release/` or `dist/ecollm.exe` on Windows), otherwise download the latest prebuilt binary from GitHub Releases, and only require Rust (`cargo`) if you pass `-Build` / `--build` (or as a local fallback).

### Post-Install Steps
1. **Open a new terminal** so `PATH` changes take effect, then verify:
   ```bash
   ecollm doctor --e2e
   ```
2. **Reload Antigravity IDE** so the status bar extension and MCP server load cleanly:
   - Press `Ctrl+Shift+P` (`Cmd+Shift+P` on macOS) → run **`Developer: Reload Window`**.

---

## CLI Usage

```bash
ecollm stats                  # View token savings summary
ecollm raw <id>               # Retrieve full uncompressed output
ecollm mode <aggressive|balanced|passthrough>
ecollm gauge                  # View Antigravity quota & savings snapshot
ecollm doctor                 # Verify plugin & hook health
ecollm doctor --e2e           # Non-mutating end-to-end diagnostic
ecollm init --uninstall       # Remove installed plugin bundle
```

---

## Build from Source (Developers)

### Prerequisites
- **Rust toolchain** (required): install from [rustup.rs](https://rustup.rs).
- **Node.js 20+** (only needed if you modify `ui/` or `ide-extension/`; prebuilt `ui/dist/gauge.html` and `ide-extension/ecollm-statusbar.vsix` are already committed).

### Full Build Order
`cargo build` embeds `ui/dist/gauge.html` and `ide-extension/ecollm-statusbar.vsix` at compile time, so build in this exact order if modifying the UI or IDE extension:

```powershell
# 1. Build Gauge MCP App UI (regenerates ui/dist/gauge.html & ide-extension/src/cockpitHtml.ts)
cd ui
npm install
npm run build
cd ..

# 2. Build & package IDE Status Bar extension (regenerates ide-extension/ecollm-statusbar.vsix)
cd ide-extension
npm install
npm run compile
npm run build
npm run package
cd ..

# 3. Build Rust release binary & install
.\scripts\install.ps1 -Build   # Windows
# or: ./scripts/install.sh --build  # Linux / macOS
```

### Run Tests
```bash
cargo test                     # Rust unit & integration tests
cd ide-extension && npm run test:dom   # Webview DOM tests
```

---

## Troubleshooting

- **Windows PowerShell: *"running scripts is disabled on this system"***
  Use `install.bat` (double-click) or run:
  ```powershell
  powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\install.ps1
  ```
- **Windows SmartScreen warning on `install.bat` or `dist/ecollm.exe`**
  Unsigned local binaries downloaded from the internet may trigger a Windows Defender SmartScreen prompt. Click **More info → Run anyway**, or compile from source with `.\scripts\install.ps1 -Build`.
- **`ecollm` is not recognized after installation**
  Close your current terminal and open a **new** terminal window so Windows/shell picks up the updated `PATH`, or invoke `%USERPROFILE%\.gemini\config\plugins\ecollm\bin\ecollm.exe` (`~/.gemini/config/plugins/ecollm/bin/ecollm` on Linux/macOS) directly.
- **IDE Status Bar still shows an older version**
  Press `Ctrl+Shift+P` (`Cmd+Shift+P` on macOS) and run **`Developer: Reload Window`**.
- **Uninstall EcoLLM**
  ```bash
  ecollm init --uninstall
  ```
