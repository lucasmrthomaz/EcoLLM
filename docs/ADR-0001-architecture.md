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

### 5. OpenCode Overlay Architecture (v2.5.1 Native Service + MCP Stdio Bridge)
- **Decision:** Expose a built-in stdio MCP server (`ecollm mcp`, registered as `ecollm-opencode` in `mcp_config.json`) and CLI (`ecollm delegate`, `ecollm opencode ...`) that probe all installed OpenCode binaries, select the highest semver version, and adapt flags by major version (`v2+`: native background `opencode service`, `--server`, `--archived`, `--worktree`, `--fork`, `-f/--file`, `current_dir` working directory, and `fast`/`default`/`deep` `provider/model#variant` routing; `v1.x`: `--attach` + `--dir` fallback).
- **Rationale:** Prevents stale PATH shims (e.g., an older npm `1.x` binary) from shadowing a newer native `2.x` installation, leverages v2.5.1's zero-cold-start background service and git worktree isolation, keeps delegated sessions archived out of interactive TUI lists by default, and lets Antigravity orchestrate ~90% of heavy execution while receiving only compact summaries and `ecollm raw <id>` cache pointers.
