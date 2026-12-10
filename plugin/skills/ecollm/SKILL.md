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

- **OpenCode Overlay (MCP + HTTP localhost / headless CLI)**:
  - `ecollm opencode status` — check OpenCode detection, version, and local HTTP server reachability
  - `ecollm opencode on` / `off` — toggle automatic OpenCode delegation
  - `ecollm opencode config --model <provider/model> --server <url> --auto-approve <true|false>`
  - `ecollm opencode serve` — start local `opencode serve` on `127.0.0.1:4096`
  - `ecollm delegate "<task>" [--dir <path>] [--new-session]` — delegate a task directly
  - MCP tools (`ecollm-opencode`): `opencode_status`, `opencode_run`, `opencode_configure`

- **Health check**:
  - `ecollm doctor`
