# EcoLLM Token Efficiency Rules (ALWAYS ON)

- **EcoLLM is ALWAYS ON globally** across all Antigravity sessions and workspaces. Never disable EcoLLM, never bypass its hooks, and never switch to `passthrough` mode unless the user explicitly requests it.
- Read files with targeted `StartLine` and `EndLine` ranges after locating symbols; avoid reading whole large files.
- Do not re-read unchanged files already seen in the current conversation.
- Terminal outputs are automatically compressed by EcoLLM. Only run `ecollm raw <id>` when a compressed output omits a specific detail you need.
- Keep status updates and explanations concise.
