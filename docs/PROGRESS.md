# Development progress

Status: implementation continues on the isolated public branch `codex/phase-0-bootstrap`; `main` remains unchanged. The local Rust worktree runner is unavailable, so the GitHub Actions Linux and Windows workflow is the source of build/test evidence.

| Phase | State | Evidence and remaining work |
|---|---|---|
| 0 Bootstrap | Complete | Offline seed validation and earlier Linux/Windows CI passed. The embedded registry contains 305 catalog targets, 15 inactive draft skills, and 15 source records. |
| 1 Storage and Master Brain | Core implemented; governance in progress | SQLite migrations v1–v7, scoped memory/evidence, CAS/idempotency, FTS, project aliases, agent grants/revocation, quotas, backup/restore-to-scratch, conflict candidates with explicit owner resolution, owner pins, feedback, scoped statistics, and owner-reviewed same-node compaction with CAS apply/undo. Master seed is inserted offline and remains inactive until an explicit owner dashboard activation. Owner-triggered retention preview/apply with verified backup and owner-reviewed starter skill inventory/activation plus deterministic MCP routing are implemented. Multi-node graph compaction/redirects, import quarantine, license review, and full skill version/disable/rollback lifecycle remain. |
| 2 MCP and handover | In progress | rmcp Streamable HTTP on loopback, scoped bearer credentials, request/body/rate limits, memory tools, bounded graph neighbors, checkpoint/session/handover tools, and bounded checkpoint schema. Actual Cursor/Codex/Claude Code smoke tests remain. |
| 3 Dashboard | First vertical slice implemented; CI validated | Embedded local page, owner token login, in-memory HttpOnly session cookie, CSRF-protected review, project statistics, bounded graph pages, evidence/revision details, conflict/compaction/retention queues, and starter skill review/activation. Run `lke serve` and open `http://127.0.0.1:7890/`; dashboard behavior has not been manually smoke-tested. |
| 4 Lifecycle and governance | In progress | Audit, quotas, verified backup, restore-to-scratch, conflict report/list/owner-resolution, owner-reviewed same-node compaction plan/apply/undo, owner-triggered retention preview/apply, skill feedback, and explicit activation of the original starter pack. Retention is manual; cross-node graph merge and full skill lifecycle remain. |
| 5–7 Optional and release hardening | Not started | Embeddings, capture adapters, scoped import/export, Windows packaging, resource/soak tests, benchmark report, client compatibility matrix and release checklist remain. |

## Latest verification

- Commit `9fbe863377b7632549d4e2cfa6eef76910d91be4`, workflow run `46313153602`: Linux and Windows format, clippy, tests and release build completed successfully for authenticated MCP session/checkpoint/handover tools.
- Commit `258afdefae316d92b45a146f3ebda7c6ede40662`, workflow run `46313925054`: Linux and Windows checks passed after correcting the valid checkpoint test fixture; this branch includes bounded graph traversal.
- Commit `964ca8dd232d4cf8ffd96e1f197e512887f51bef`, workflow run `46314214058`: clippy failed because dashboard storage APIs were added before their callers. The dashboard wiring is in commit `dec6d2416830fcb5fdc63f863b7992a2aaae0d66`; its new Linux/Windows run `46314979955` is pending.
- No project/user data has been imported, no external skills activated, no client config edited, and no merge or release performed.

## Work log

- 2026-11-30: Reviewed repository instructions and v0.2 specifications; kept changes on the feature branch.
- 2026-11-30: Implemented SQLite scoped storage, offline Master seed, project aliases, quotas, secret-like content rejection, verified backups and restore previews.
- 2026-11-30: Added agent credentials with hash-only persistence, per-call grant checks, scoped idempotency, evidence result metadata, and request IDs.
- 2026-11-30: Added session creation, sequence-CAS checkpoints with a latest-three retention rule, atomic close/handover, and cross-agent same-scope handover reads. Checkpoint summaries reject unknown fields and are bounded.
- 2026-11-30: Added authenticated MCP tools for session lifecycle and bounded graph neighbors.
- 2026-11-30: Added the first embedded owner dashboard slice with loopback Host/Origin checks, expiring HttpOnly session cookies, CSRF validation, bounded login/session maps, real SQLite graph pages, revision/evidence details and draft review. Automated CI is pending; actual browser and MCP-client compatibility are not verified.

## Next actions

1. Resolve Linux/Windows CI results for the dashboard commit and fix compiler, lint, or test findings.
2. Exercise MCP initialization, list-tools, read, write, revoke, reconnect and cross-agent handover with the official SDK; document client-version smoke results separately.
3. Add conflict reporting/listing and owner review, then compaction plan/apply/undo with CAS and failure-injection coverage.
4. Add pinning and retention policies, bounded maintenance and scoped import/export quarantine.
5. Extend dashboard with conflict, maintenance, agent and skill views; complete P0 gates before describing this as production-ready.

## Known gaps

This is still a development branch, not a complete release. Remaining release work includes actual MCP-client compatibility, dashboard browser smoke coverage, idempotency/audit cleanup policy, import/export quarantine and license governance, skill versioning/disable/rollback, context-envelope integration, Windows packaging, performance benchmarks, and release hardening. Keep these gaps visible until they have implementation and evidence.

- 2026-11-30: Added schema v3 conflict candidates, scoped MCP reporting/listing, and owner dashboard resolution that keeps the current assertion or accepts a candidate under revision CAS. Conflicting writes and generic draft review cannot bypass owner resolution. Linux/Windows CI passed in run 42.

- 2026-11-30: Added owner-controlled pin/unpin, scoped revision feedback that never changes truth state, and MCP memory statistics. Migration v4 passed Linux and Windows CI in run 42.

- 2026-11-30: Added same-node compaction proposals from agents, bounded pending review, owner approve/reject, evidence-preserving revision creation, and CAS undo. Pinned or conflicted nodes are refused, and plans expire after 24 hours. Linux/Windows CI passed after a Clippy correction (run 46319425199).
- 2026-11-30: Added owner-triggered retention preview and apply for old superseded revisions in personal/project scopes. The preview is bounded and hash-bound; apply revalidates candidates, excludes pinned/referenced history and Master, and creates a verified database backup before deleting revisions/evidence. Linux/Windows CI passed in run 46320530495.

- 2026-11-30: Added owner-reviewed starter skill inventory and hash-bound activation, active-only MCP list/search/get/route/feedback tools, deterministic lexical scoring with serialized byte caps, and scoped skill feedback. Master read remains explicit per agent; activation never occurs during init. CI pending for this slice.
