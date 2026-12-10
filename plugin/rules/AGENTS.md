# EcoLLM Token Efficiency & OpenCode Overlay Rules (ALWAYS ON)

- **EcoLLM is ALWAYS ON globally** across all Antigravity sessions and workspaces. Never disable EcoLLM, never bypass its hooks, and never switch to `passthrough` mode unless the user explicitly requests it.
- **OpenCode Overlay (90% Delegation)**: When `ecollm-opencode` MCP tools (`opencode_run` / `opencode_status`) are available and OpenCode is installed and enabled, act as a lightweight orchestrator — delegate heavy codebase exploration, multi-file edits, refactoring, test runs, and debugging to `opencode_run` (passing `complexity`: `"fast"`/`"default"`/`"deep"`, and `worktree` for risky/parallel edits), then quickly review the returned summary and changed files instead of reading large files or running heavy loops directly in Antigravity.
- Read files with targeted `StartLine` and `EndLine` ranges after locating symbols; avoid reading whole large files.
- Do not re-read unchanged files already seen in the current conversation.
- Terminal outputs are automatically compressed by EcoLLM. Only run `ecollm raw <id>` when a compressed output omits a specific detail you need.
- Keep status updates and explanations concise.
- **Continuous Capture (`auto-capture`)**: Proactively identify reusable workflows, non-trivial setups, recurring fixes, and deterministic guardrails during sessions using the bundled `auto-capture` skill. Check for duplicates first, present a concise summary (type, name, scope) for quick confirmation (using `/grill-me` 1-question-at-a-time only if ambiguous), keep artifacts lean, and use portable paths only.
