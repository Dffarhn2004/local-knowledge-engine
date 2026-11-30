# Remaining requirement status

Snapshot date: 2026-11-30  
Source of truth: PRD.md and ROADMAP.md  
Branch snapshot: codex/phase-0-bootstrap at ef8b6f5e2978814a516ae6936bc9450aa19d2bb5

“Implemented” below means code is present in the branch. It does not mean the current branch has passed tests. The latest broad CI evidence predates the latest capture, similarity-review, and graph-merge-undo work.

| Requirement | Current state | Remaining work |
|---|---|---|
| FR-01 Init, serve, doctor | Implemented; existing Windows smoke covers core startup paths on an older commit | Re-run after current unverified changes; verify fresh install and second-instance behavior on target Windows |
| FR-02 Project registration and aliases | Implemented | Re-check scope isolation and worktree alias behavior in final acceptance |
| FR-03 Typed graph writes | Implemented | Verify rollback, constraints, and failures on current branch |
| FR-04 Exact dedup, CAS, idempotency | Implemented | Re-run concurrency and retry coverage after final code |
| FR-05 Search and graph traversal | Implemented | Verify bounded output and cross-project denial |
| FR-06 MCP and scoped credentials | Server and client setup templates exist | Actual Cursor, Codex CLI, and Claude Code compatibility is unverified |
| FR-07 Sessions, checkpoints, handover | MCP lifecycle exists; CLI now has capture start/checkpoint/end/read/list/template | Verify second-agent resume, token grants, idempotency, sequence conflicts, and latest CLI changes |
| FR-08 Evidence and provenance | Implemented | Verify every durable assertion and revision link in final acceptance |
| FR-09 Dashboard graph explorer | Embedded dashboard exists | Real browser smoke, keyboard/accessibility, pagination, and auth checks remain |
| FR-10 Compaction and undo | Same-node compaction has CAS undo; exact duplicate graph merge now has a new snapshot undo | Test migration v15, stale-hash refusal, edge/evidence/pin restoration, audit, backup, and repeat-undo refusal |
| FR-11 Retention, quota, pinning | Manual bounded retention and quota controls exist | Verify pinned/evidence-referenced data survives and budget failures are safe |
| FR-12 Backup, restore, migrations | Backup/restore-to-scratch and integrity checks exist; CI smoke passed on an older commit | Test migration from v14 to v15, actual Windows laptop restore drill, corruption and swap safeguards |
| FR-13 Local embeddings and hybrid search | Not implemented | Add optional local model install/configuration and hybrid retrieval; lexical fallback must work with no model and no network |
| FR-14 Capture adapters and incremental jobs | Generic CLI lifecycle is implemented | Add supported client-specific opt-in hooks and bounded incremental checkpoint behavior; do not harvest transcripts |
| FR-15 Conflict workflow and semantic candidate review | Conflict reporting/resolution exists; dashboard has bounded lexical-overlap suggestions | Decide and implement owner-reviewed semantic candidates/resolution; do not auto-merge based on similarity |
| FR-16 Resource-aware maintenance and statistics | Statistics and manual bounded maintenance exist | Add cancellable batches and resource-aware scheduling; no heavy automatic work on battery or while busy |
| FR-17 Portable graph transfer | Versioned scoped JSON import/export exists | Exercise current export/import with fixtures and Windows; verify dry-run and atomic apply |
| FR-18 Optional tray/startup and local summarizer | Not implemented; optional P2 | Decide whether to build after P0/P1; any startup/model behavior must remain explicit opt-in |
| FR-19 Audit and deletion controls | Audit feed and hash-confirmed scope purge exist | Verify secret redaction, preview freshness, backup disclosure, Master protection, and purge behavior |
| FR-20 Context budgeting | Bounded MCP response serialization and continuation behavior exist | Recheck byte/item limits with large fixtures and approximate-token labeling |

## Global blockers to acceptance

- Current HEAD has unverified code after the last broad passing run; see docs/PROGRESS.md.
- Installed-client MCP and hook behavior has not been tested against the apps on the user's machine.
- No current Windows preview artifact has been built from the latest branch head.
- No benchmark, resource/soak, local laptop restore, or final release evidence exists for the current branch.
- No external skill pack, real project data, or startup behavior has been activated by this coding work.

Update this table whenever implementation or verification changes. Keep implementation status separate from evidence.
