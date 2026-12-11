# EcoLLM Token Efficiency & OpenCode Overlay Rules (ALWAYS ON)

- **EcoLLM is ALWAYS ON globally** across all Antigravity sessions and workspaces. Never disable EcoLLM, never bypass its hooks, and never switch to `passthrough` mode unless the user explicitly requests it.
- **OpenCode-First Execution (Always Primary Until Tokens Exhausted)**: Whenever `ecollm-opencode` MCP tools (`opencode_run` / `opencode_status`) are available and OpenCode is installed and enabled, **always use OpenCode primarily** for codebase exploration, implementation, file edits, refactoring, test runs, and debugging until OpenCode's tokens/quota are exhausted or unavailable. Keep Antigravity strictly as orchestrator (planning, delegation, quick review, and fallback only upon OpenCode token/quota exhaustion or explicit user request).
- **Workspace Handoff Ledger**: When delegating, pass `context`, `constraints`, and `expected_outputs` to `opencode_run` (or `ecollm delegate --context/--constraint/--expected`) so zero context is lost and decisions, invariants, and deliverables persist per workspace. Inspect or clear the ledger with `ecollm opencode handoff [--clear] [--dir <path>]`.
- Read files with targeted `StartLine` and `EndLine` ranges after locating symbols; avoid reading whole large files.
- Do not re-read unchanged files already seen in the current conversation.
- Terminal outputs are automatically compressed by EcoLLM. Only run `ecollm raw <id>` when a compressed output omits a specific detail you need.
- Keep status updates and explanations concise.
- **Continuous Capture (`auto-capture`)**: Proactively identify reusable workflows, non-trivial setups, recurring fixes, and deterministic guardrails during sessions using the bundled `auto-capture` skill. Check for duplicates first, present a concise summary (type, name, scope) for quick confirmation (using `/grill-me` 1-question-at-a-time only if ambiguous), keep artifacts lean, and use portable paths only.
