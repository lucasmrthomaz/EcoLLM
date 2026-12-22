# ADR-0005: Profile-Driven Delegation Enforcement & Post-429 Cooldown Recovery

- **Status:** Accepted
- **Date:** 2026-12-22
- **Extends:** [ADR-0004](ADR-0004-real-telemetry-e2e-verification.md)

## Context

In production usage, two behavioral gaps made EcoLLM profiles feel ineffective and caused OpenCode delegation to stop working:

1. **Profiles only affected terminal filter budgets:** Switching between `balanced`, `aggressive`, and `passthrough` (via `ecollm mode` or the Cockpit UI) only changed `cfg.profile`, leaving `opencode.enforce_delegation`, `direct_edit_limit`, `direct_edit_max_lines`, and `max_summary_chars` untouched. Users switching profiles saw no difference in OpenCode delegation behavior, and `passthrough` did not disable forced delegation.
2. **Silent stall after 429 cooldown expiry:** In `src/hooks.rs`, `PreInvocation` only injected the `"OpenCode-First is ACTIVE"` instruction once per conversation (`if !state.opencode_announced`). After a 429 cooldown triggered fallback to Antigravity direct edits and later expired, the hook never re-announced that OpenCode was available again.

## Decisions

1. **Unified `Config::apply_profile(profile)` (`src/config.rs`, `src/main.rs`, `src/mcp.rs`):**
   - `passthrough`: disables both terminal compression and forced OpenCode delegation (`enforce_delegation = false`), and `PreToolUse` / `PreInvocation` immediately bypass enforcement.
   - `balanced`: moderate terminal compression (`max_summary_chars = 12_000`) + smart OpenCode delegation (`enforce_delegation = true`, `direct_edit_limit = 0`, `direct_edit_max_lines = 15`).
   - `aggressive`: maximum terminal compression (`max_summary_chars = 6_000`) + strict OpenCode delegation (`enforce_delegation = true`, `direct_edit_limit = 0`, `direct_edit_max_lines = 0`).
2. **Post-429 recovery re-announcement (`src/hooks.rs`):** Added `was_in_cooldown: bool` to `ConvNoticeState`. When `active_cooldown()` clears after being set, `PreInvocation` immediately re-announces `"OpenCode cooldown expired — OpenCode-First is ACTIVE again"`.
3. **Transparent Cockpit UI (`ui/src/cockpit.ts`):** Updated the profile selector labels to state each profile's exact compression and delegation rule.
4. **Real verification (`src/hooks.rs`):** Added `profiles_control_both_compression_and_delegation_and_recover_after_429` proving end-to-end behavior for all 3 profiles and post-429 recovery.

## Consequences
- Every profile switch produces an immediate, observable, and tested change across both terminal compression and OpenCode delegation.
- Ongoing conversations automatically resume OpenCode-First delegation once a 429 cooldown expires.
