# Implementation queue

This queue turns the open PRD items into bounded code slices. Update docs/PROGRESS.md after each slice. The owner currently wants blind coding; verification is deferred and must stay marked NOT RUN.

## Q0 — Current branch integration hardening

**Priority:** First  
**Files:** src/main.rs, src/storage.rs, src/dashboard.rs, assets/dashboard.html, migrations/0015_graph_merge_undo.sql, docs/CAPTURE_ADAPTERS.md  
**Requirements:** FR-07, FR-10, FR-14, FR-15, FR-19

- Read the live branch, then statically trace new CLI capture commands through grant checks and storage lifecycle functions.
- Ensure sequence and idempotency errors are surfaced without printing credentials or summary contents.
- Ensure the v15 undo snapshot restore covers node revisions, revision evidence, pins, edges, edge evidence, and redirect removal.
- Ensure undo compares the complete post-merge snapshot, creates a backup, audits the operation, and refuses after intervening graph changes.
- Ensure snapshot and scan limits are enforced before expensive or irreversible work.
- Keep lexical candidate results read-only and label their heuristic basis clearly.
- No tests/build/CI during blind-code phase; write the feature-specific checks into docs/VALIDATION_MATRIX.md for later.

## Q1 — Optional local embeddings and hybrid search

**Priority:** P1 / FR-13

- Define an explicit local model directory/configuration. Do not download models automatically.
- Store model identifier, version, dimensions, file hash, license note, and install state; reject incompatible model metadata.
- Add a provider boundary so no-model startup remains fully functional.
- Implement a bounded embedding index and combine vector similarity with existing lexical and graph signals.
- Keep project scope filters mandatory in every candidate lookup.
- Add owner-visible install/remove/status controls and report disk/memory cost before activation.
- Preserve deterministic lexical search when no model is installed or model loading fails.
- Do not send local text or embeddings to a cloud API.
- Later acceptance: model disabled, installed offline, corrupt model, incompatible dimensions, scoped search, byte-budget enforcement, resource use, and relevant fixture scores.

## Q2 — Client-specific capture adapters

**Priority:** P1 / FR-14

- Start from the existing generic CLI in docs/CAPTURE_ADAPTERS.md.
- Select explicit supported hook points for Cursor, Codex CLI, or Claude Code; confirm schemas against official client documentation before encoding them.
- Require a client-generated bounded summary file or structured hook input. Never read client transcript databases or scrape chat logs.
- Make start/checkpoint/end idempotency keys stable across retries and bind each hook to one granted scope.
- Keep hook installation manual and opt-in; provide uninstall instructions and a no-hook fallback.
- Add incremental checkpoint cadence that is bounded by time and summary size; never create a background transcript harvester.
- Later acceptance: one synthetic session per client, clean revocation, retry behavior, and resume through handover.

## Q3 — Semantic conflict and candidate review

**Priority:** P1 / FR-15

- Keep the current token-overlap candidates explicitly labeled as heuristic suggestions.
- Design a review object that binds candidate IDs, current revisions, evidence, scope, and decision text to a stale-state hash.
- Let an owner keep both claims, mark a contradiction, or author a merged assertion with evidence. Never auto-merge from similarity alone.
- Preserve revision and source provenance; create a verified backup before destructive graph rewrites.
- Reuse or extend CAS-guarded undo without allowing cross-project edges or silently moving pins.
- Keep candidate generation bounded and cancellable; show why a pair was surfaced.
- Later acceptance: contradictory claims coexist as disputed; stale review is rejected; no evidence/pin loss; undo after no further changes; refusal after later changes.

## Q4 — Resource-aware maintenance

**Priority:** P1 / FR-16

- Inventory existing manual retention, compaction, merge, import, and backup limits.
- Define a single maintenance-job contract with scope, batch size, progress, cancellation token, and result summary.
- Keep all jobs owner-triggered initially; do not add a background service or boot task.
- Add a portable best-effort resource policy. Defer heavy work on battery, low-memory, high-load, or while the database is busy; expose the reason and let the owner run a one-shot override.
- Add pause/cancel checks between batches and preserve transactions at safe boundaries.
- Bound queue length, work per batch, response size, and retained job history.
- Later acceptance: cancel before/during a job, database contention, low-resource conditions, restart recovery, and no partial corruption.

## Q5 — Optional P2 capabilities

**Priority:** P2 / FR-18

- Decide whether tray/startup and local summarization are worth adding after P0/P1.
- Keep all startup registration and model installation explicit and reversible.
- Never elevate privileges, auto-download a model, or run a summarizer without owner action.
- If deferred, document that decision rather than treating the P2 item as an accidental omission.

## Q6 — Final verification and packaging

**Priority:** Final gate  
**See:** docs/VALIDATION_MATRIX.md

- Do not run during the current blind-code phase unless the owner changes this instruction.
- After authorization, run all required Rust, audit, Windows, MCP-client, restore, and resource gates.
- Record exact commit, commands, exit codes, artifacts, and unresolved failures.
- Do not merge to main or call the product release-ready without explicit owner approval.
