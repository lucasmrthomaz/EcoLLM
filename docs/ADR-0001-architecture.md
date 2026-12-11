# ADR-0001: EcoLLM Architecture & Antigravity Plugin Design

- **Status:** Accepted
- **Date:** 2026-12-10
- **Decision Makers:** User & Antigravity Agent

## Context

LLM coding agents spend a substantial portion of their context window on verbose terminal outputs (test logs, package manager progress, git diffs/status, directory listings) and redundant file reads. Antigravity provides synchronous lifecycle hooks (`PreToolUse`, `PreInvocation`), plugins (`plugin.json`), rules (`rules/AGENTS.md`), and skills (`skills/<name>/SKILL.md`).

## Decisions

### 1. Rust for the CLI and Hook Engine
- **Decision:** Implement `ecollm` as a native Rust binary.
- **Rationale:** Antigravity hooks execute synchronously on the critical path of every tool call and model invocation. Rust compiles to a single, zero-dependency binary with sub-5ms startup/execution latency, avoiding interpreter startup overhead (40-80ms in Node/Python).

### 2. Antigravity Plugin Bundle
- **Decision:** Package EcoLLM as an Antigravity plugin (`plugin.json`, `hooks.json`, `rules/AGENTS.md`, `skills/ecollm/SKILL.md`, `assets/logo.svg`).
- **Rationale:**
  - `PreToolUse` (`run_command`) transparently rewrites shell commands via `overwrite.CommandLine` to route through `ecollm exec`, requiring zero changes to agent prompts.
  - `PreInvocation` (`invocationNum == 0`) emits discreet `metadata.user_markdown` notices (with `systemMessage: ""`) for savings milestones and `/compact` suggestions at 60%/80% context budget—consuming 0 model tokens until the 80% critical threshold.
  - `rules/AGENTS.md` enforces lean reading and concise responses, while `skills/ecollm/SKILL.md` provides progressive-disclosure documentation for `ecollm stats`, `ecollm raw`, `ecollm mode`, and `ecollm doctor`.

### 3. Balanced-First Compression with Raw Output Cache
- **Decision:** Default to `Balanced` profile (with `Aggressive` and `Passthrough` alternatives), preserve all compiler/test errors and stacktraces, and cache uncompressed outputs under `<data_dir>/cache/<id>.txt`.
- **Rationale:** Prevents "blind" debugging caused by over-aggressive truncation while still achieving high token savings on passing tests, builds, git status/logs, and search results. Agents or users can inspect the exact raw output via `ecollm raw <id>`.

### 4. Strict Path Portability & Self-Installing Distribution (`ecollm init`)
- **Decision:** Embed the plugin bundle (`plugin.json`, `assets/logo.svg`, `rules/AGENTS.md`, `skills/ecollm/SKILL.md`, `skills/auto-capture/SKILL.md`) into the Rust binary via `include_str!` and expose `ecollm init`. Never hardcode user home paths or usernames anywhere in code, hooks, scripts, or docs.
- **Rationale:** Any new machine can bootstrap the complete EcoLLM plugin (including `auto-capture`, OS-specific `hooks.json` and `mcp_config.json`, initial `config.json`, `PATH` registration, and `ecollm doctor` verification) from a single binary or the thin `scripts/install.ps1` / `scripts/install.sh` wrappers. All path resolution uses `ECOLLM_DATA_DIR`, `PLUGIN_DATA`, `%LOCALAPPDATA%` / `$XDG_DATA_HOME`, `%USERPROFILE%` / `$env:USERPROFILE`, or `$HOME`. Hook `overwrite.CommandLine` dynamically detects if the binary resides under `USERPROFILE` or `HOME` and emits portable shell expressions (`Join-Path $env:USERPROFILE ...` on Windows, `"$HOME/..."` on Unix).

### 5. OpenCode Overlay Architecture (v2.5.1 Native Service, Guardrail & Visibility)
- **Decision:** Expose a built-in stdio MCP server (`ecollm mcp`, registered as `ecollm-opencode` in `mcp_config.json`) and CLI (`ecollm delegate`, `ecollm opencode ...`) that probe all installed OpenCode binaries, select the highest semver version, and adapt flags by major version (`v2+`: native background `opencode service` auto-started best-effort on `ecollm init`, `--server`, `--archived` defaulting to `false` for OpenCode UI visibility, `--worktree`, `--fork`, `-f/--file`, `current_dir` working directory, and `fast`/`default`/`deep` `provider/model#variant` routing; `v1.x`: `--attach` + `--dir` fallback).
- **Enforcement & Visibility:** `PreToolUse` (`run_command|write_file|edit_file`) enforces an OpenCode-First delegation guardrail (`enforce_delegation = true`, `direct_edit_limit = 0/turn` by default, exempting `.gemini/antigravity/brain/` and `.gemini/config/`) that denies direct workspace edits and redirects to `ecollm_ecollm-opencode/opencode_run` until OpenCode tokens/quota are exhausted or unavailable (or the user explicitly overrides). `PreInvocation` (`invocationNum == 0`) resets the per-turn counter, announces the OpenCode-First overlay once, and emits zero-token `metadata.user_markdown` badges after OpenCode delegations.
- **Rationale:** Prevents stale PATH shims from shadowing a newer native `2.x` installation, leverages v2.5.1's zero-cold-start background service and git worktree isolation, keeps delegated sessions visible in OpenCode Desktop/TUI by default, and guarantees Antigravity acts as an orchestrator while OpenCode performs primary execution until token/quota exhaustion.

### 6. EcoLLM Gauge MCP App (Inline Chip + Popover, Dual Telemetry)
- **Decision:** Ship a self-contained MCP App built with `@modelcontextprotocol/ext-apps` and bundled by esbuild into a single file (`ui/dist/gauge.html`), embedded via `include_str!` and served as `ui://ecollm/gauge.html` (`text/html;profile=mcp-app`). `ecollm_gauge` renders inline as a compact pill Chip (no side-pane entrypoints) that toggles a popover card; the app-only `ecollm_gauge_data` tool handles refresh and settings.
- **Runtime & Telemetry:** The chip shows Antigravity remaining %, OpenCode active tokens/offload %, and tokens saved today. The popover adds dual speedometers (Antigravity: real `transcript.jsonl` tokens vs. `daily_quota_tokens`; OpenCode: real `opencode stats --json` vs. optional `opencode_daily_quota_tokens`, `0` = Free teal ring), a combined offload bar/autonomy multiplier, and compact settings. It polls `ecollm_gauge_data` every ~5s when visible (15s server-side OC stats cache), consuming 0 model tokens; `PreInvocation` emits matching fuel badges.
- **Rationale:** Keeps the gauge unobtrusive inline while offering honest local dual-source telemetry on demand, without adding model context and while remaining a single embedded, theme-aware HTML asset.

### 7. EcoLLM Status Bar IDE Extension (Native Antigravity IDE / VS Code)
- **Decision:** Ship a dependency-free (`vscode` + Node built-ins) TypeScript extension in `ide-extension/`, bundled by esbuild and packaged as `ecollm-statusbar.vsix`. `ecollm init` embeds the VSIX via `include_bytes!`, writes it to the plugin `ide/` directory, and installs it with `antigravity-ide --install-extension <vsix> --force` (best effort; never fails init). The CLI is resolved via `PATH` (or the Windows `%LOCALAPPDATA%` / macOS `.app` locations) with no hardcoded usernames.
- **UX:** Adds a status bar chip next to "Antigravity" (`AGY remaining% · OC offload% · +saved`, zone-colored), a rich hover popup (`MarkdownString` with command links), a QuickPick menu (refresh, profile, OpenCode toggle, AGY/OC quotas), and a detailed webview panel with dual inline-SVG speedometers updated live from `ecollm gauge --json`.
- **Rationale:** Gives the gauge a native, always-visible home in the IDE while keeping the inline MCP App chip available inside chat; installation is replicable via `ecollm init` with no per-machine setup.

### 8. Bidirectional Context Handoff Ledger & Lossless NDJSON Return
- **Decision:** Persist a per-workspace handoff ledger at `<data_dir>/handoff/<FNV-1a workspace hash>.json` (`WorkspaceHandoff` with recent `HandoffEntry` turns, merged/pinned constraints capped at 12, last session ID). Delegations accept `context`, `constraints`, and `expected_outputs` (CLI `ecollm delegate --context/--constraint/--expected`, MCP `opencode_run`) and render them into a structured `<ecollm_handoff>` preamble (recent turns, active constraints, context, expected outputs) before the `<task>`. `opencode_status` exposes `handoff_entries`/`pinned_constraints`; `opencode_configure` supports `clear_handoff` and `inject_handoff_context`; `ecollm opencode handoff [--clear] [--dir <path>]` inspects or clears the ledger.
- **Lossless Return:** Parse full NDJSON events (assistant text, tool actions, files touched, commands, errors) instead of flattening to text, preserve long outputs (summary budget up to 12,000 chars by default) with Head (~45%) + Tail (~50%) + an omitted-middle Section Index marker, and write a human-readable structured log (summary, tool actions, errors, git status/diff stat, raw NDJSON) to the raw cache (`ecollm raw <id>`). Stale saved sessions that fail with a not-found/invalid error auto-retry once with a fresh session (`new_session`) seeded by the same handoff context.
- **Rationale:** Keeps Antigravity and OpenCode aligned across turns and sessions while guaranteeing that compression never silently drops the informative middle (headings/sections), tool-level provenance, or recoverable raw detail.
