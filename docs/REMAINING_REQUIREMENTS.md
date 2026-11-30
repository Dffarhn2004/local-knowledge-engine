# Remaining requirement status

Snapshot date: 2026-12-01  
Source of truth: PRD.md and ROADMAP.md  
Branch: main (phase-0 bootstrap already merged)

“Implemented” below means code is present on `main`. It does not mean the current branch has passed tests. The latest broad CI evidence predates capture hooks, semantic reviews, maintenance jobs, embeddings, similarity-review, graph-merge-undo, and Q0 hardening work.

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
| FR-13 Local embeddings and hybrid search | Implemented (unverified) | Local pack install/activate/reindex + hybrid FTS/vector search with lexical fallback; run VALIDATION_MATRIX embedding checks before acceptance |
| FR-14 Capture adapters and incremental jobs | Implemented (unverified): generic CLI + Cursor/Codex/Claude opt-in hooks | Verify synthetic sessions per client, cadence, revocation, and no transcript harvest |
| FR-15 Conflict workflow and semantic candidate review | Implemented (unverified): conflicts + heuristic candidates + owner semantic review object | Verify keep_both/contradiction/author_merged, stale hash, backup, and no auto-merge |
| FR-16 Resource-aware maintenance and statistics | Implemented (unverified): statistics + manual retention + maintenance-job contract | Verify cancel/defer/override, batch bounds, and no background service |
| FR-17 Portable graph transfer | Versioned scoped JSON import/export exists | Exercise current export/import with fixtures and Windows; verify dry-run and atomic apply |
| FR-18 Optional tray/startup and local summarizer | Deferred for v1 usable release (ADR-022) | Tray/startup deferred: no automatic startup without owner authorization; no elevated service; loopback foreground process first. Local summarizer deferred: optional model/paid risk; FR-13 offline embeddings already exist without auto-download; summarizer needs separate opt-in, lifecycle, and threat model. Revisit only with explicit owner authorization after P0/P1 verification. |
| FR-19 Audit and deletion controls | Audit feed and hash-confirmed scope purge exist | Verify secret redaction, preview freshness, backup disclosure, Master protection, and purge behavior |
| FR-20 Context budgeting | Bounded MCP response serialization and continuation behavior exist | Recheck byte/item limits with large fixtures and approximate-token labeling |

## Global blockers to acceptance

- Current HEAD has unverified code after the last broad passing run; see docs/PROGRESS.md.
- Installed-client MCP and hook behavior has not been tested against the apps on the user's machine.
- No current Windows preview artifact has been built from the latest branch head.
- No benchmark, resource/soak, local laptop restore, or final release evidence exists for the current branch.
- No external skill pack, real project data, or startup behavior has been activated by this coding work.

Update this table whenever implementation or verification changes. Keep implementation status separate from evidence.
