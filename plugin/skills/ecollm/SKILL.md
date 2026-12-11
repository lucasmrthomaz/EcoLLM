---
name: ecollm
description: Manage EcoLLM Token Saver — view token savings stats, retrieve raw uncompressed command outputs, switch compression profiles, diagnose hook health, and orchestrate OpenCode overlay delegation.
---

# EcoLLM Token Saver & OpenCode Overlay

EcoLLM transparently compresses noisy terminal outputs via `PreToolUse`, displays zero-token savings/context notices via `PreInvocation`, and bridges to a local OpenCode installation via MCP (`ecollm-opencode`) and CLI.

## Commands

- **View token savings**:
  - `ecollm stats` (add `--json` or `--conversation <id>`)

- **Retrieve full uncompressed output** (when a compressed result shows `raw: ecollm raw <id>`):
  - `ecollm raw <id>` (or `ecollm raw --list`)

- **Switch compression profile**:
  - `ecollm mode balanced` (default) | `aggressive` | `passthrough`

- **OpenCode Overlay (v2.5.1+ native service & v1 fallback)**:
  - `ecollm opencode status` — check detected OpenCode version, native background service status, and model tiers
  - `ecollm opencode service start|stop|restart|status` — manage the native v2 background server (zero cold start)
  - `ecollm opencode on` / `off` — toggle automatic OpenCode delegation
  - `ecollm opencode config --model <provider/model#variant> --model-fast <...> --model-deep <...> --archived <false|true> --enforce-delegation <true|false> --direct-edit-limit <0>` (defaults: `archived=false`, `enforce_delegation=true`, `direct_edit_limit=0`; OpenCode-First until token/quota exhaustion)
  - `ecollm delegate "<task>" [--context <text>] [--constraint <text>] [--expected <text>] [--complexity fast|default|deep] [--worktree <name>] [--fork] [-f <file>] [--new-session]`
  - `ecollm opencode handoff [--clear] [--dir <path>]` — inspect or clear the per-workspace handoff ledger (recent turns, pinned constraints, last session)
  - MCP tools (`ecollm-opencode`): `opencode_status`, `opencode_run`, `opencode_configure`. Pass `context`, `constraints`, and `expected_outputs` to `opencode_run` so zero context is lost: decisions, invariants, and deliverables are injected into the prompt and persisted in the workspace handoff ledger. Inspect or clear it with `ecollm opencode handoff [--clear]`.

- **Health check**:
  - `ecollm doctor`
