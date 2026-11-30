# Development progress

Status: implementation continues on the isolated public branch `codex/phase-0-bootstrap`; `main` remains unchanged. The local Rust worktree runner is unavailable, so the GitHub Actions Linux and Windows workflow is the source of build/test evidence.

| Phase | State | Evidence and remaining work |
|---|---|---|
| 0 Bootstrap | Complete | Offline seed validation and earlier Linux/Windows CI passed. The embedded registry contains 305 catalog targets, 15 inactive draft skills, and 15 source records. |
| 1 Storage and Master Brain | Core implemented; governance in progress | SQLite migrations v1–v14, scoped memory/evidence, CAS/idempotency, FTS, project aliases, agent grants/revocation, quotas, backup/restore-to-scratch, conflict review, pins, feedback, statistics, same-node compaction with CAS undo, and owner-triggered retention. Master supports multiple active packs, searchable/paged owner inventory, text-only import quarantine and bounded inline text resources, license review, hash-bound manifest correction, activation, ordered rollback, exact-version revocation, and active-only resource reads. Scope purge is hash-bound, backed up, and blocked for Master. Project exceptions suppress only exact skill revisions; outcome feedback requires a fixed task category and evidence reference and is summarized per project and category. Remaining lifecycle work includes semantic multi-node merge/undo; exact-duplicate graph merge, bounded ID redirects, scoped skill exceptions, and project outcome evaluation are implemented. |
| 2 MCP and handover | Implemented; client compatibility pending | rmcp Streamable HTTP on loopback, scoped bearer credentials, request/body/rate limits, memory tools, bounded graph neighbors, checkpoint/session/handover tools, bounded checkpoint schema, optional project-context skill routing, and active reviewed skill resource reads under one byte budget. CI exercises initialization, tool discovery, and a bounded resource call; installed Cursor/Codex/Claude Code compatibility remains unverified. |
| 3 Dashboard | Implemented; latest code CI passed | Embedded local page, owner token login, in-memory HttpOnly session cookie, CSRF-protected review, project statistics, bounded graph pages, evidence/revision details, conflict/compaction/retention queues, multi-pack skill inventory/import lifecycle, redacted audit feed, and scope purge preview/apply. Browser smoke testing remains outstanding. |
| 4 Lifecycle and governance | In progress | Audit feed, quotas, verified backup, restore-to-scratch, conflict report/list/owner-resolution, same-node compaction plan/apply/undo, retention preview/apply, scope purge with stale-hash rejection, skill feedback, and explicit starter/imported skill lifecycle. Retention is manual; exact-duplicate graph merge is implemented with verified backup and redirects, while semantic merge/undo and full release gates remain. |
| 5–7 Optional and release hardening | In progress | Windows preview ZIP now includes a reusable smoke script; CI exercises isolated init, doctor, backup/restore, dashboard HTTP, and second-instance refusal. Embeddings, capture adapters, scoped import/export, measured resource/soak tests, benchmark report, compatibility matrix, and signed release packaging remain. |

## Latest verification

- Linux/Windows CI passed for multi-active-pack inventory in run 46326249308, paged skill inventory in run 46326927534, and scope purge stale-hash/Master-protection/verified-backup coverage in run 46327557840.
- The purge API and dashboard-route slice passed Linux/Windows CI in run 46327283430.
- The full audit, exact-version revocation, provenance/search, and dashboard wiring commit `2919923` passed Linux and Windows CI in run 46328636097, including Clippy, tests, release builds, and seed validation.
- Latest Windows preview: run 46341502886 passed Linux/Windows format, Clippy, all tests, release builds, and seed validation; Windows smoke verified init, doctor, backup/restore, dashboard HTTP, second-instance refusal, and packaging. Coverage includes MCP initialization/tool discovery, resource denial without the Master read grant, authorized resource read, and the exact 12 KiB/12 KiB+1 resource boundary. Artifact `lke-windows-x64-cede1f0d599bf03ec50892cd6c0fd40f7336b0f1` (ID 15341664131, ZIP SHA-256 `02ee8a450061e68e4b1bfeee17e5c510c0880090181d002c79db5dc7c9cb5744`) expires 2026-12-07. The ZIP contains the binary, client setup guide, rerunnable smoke script, and checksum file.
- `docs/CLIENT_SETUP.md` now documents source build, test-binary download, project registration, and environment-based client configuration. These client configs are templates and have not been smoke-tested against installed apps.
- No real project data was ingested and no client configuration was applied to a user's machine. Main remains unchanged; no release was created.
## Work log

- 2026-11-30: Reviewed repository instructions and v0.2 specifications; kept changes on the feature branch.
- 2026-11-30: Implemented SQLite scoped storage, offline Master seed, project aliases, quotas, secret-like content rejection, verified backups and restore previews.
- 2026-11-30: Added agent credentials with hash-only persistence, per-call grant checks, scoped idempotency, evidence result metadata, and request IDs.
- 2026-11-30: Added session creation, sequence-CAS checkpoints with a latest-three retention rule, atomic close/handover, and cross-agent same-scope handover reads. Checkpoint summaries reject unknown fields and are bounded.
- 2026-11-30: Added authenticated MCP tools for session lifecycle and bounded graph neighbors.
- 2026-11-30: Added the first embedded owner dashboard slice with loopback Host/Origin checks, expiring HttpOnly session cookies, CSRF validation, bounded login/session maps, real SQLite graph pages, revision/evidence details and draft review. Automated CI is pending; actual browser and MCP-client compatibility are not verified.

## Next actions

1. Smoke-test the preview on Windows and the installed MCP clients; record actual results without ingesting sensitive data.
2. Decide whether semantic graph merge/undo is needed; keep exact merges hash-bound and owner-only.
3. When actual apps and a browser are available, record the compatibility matrix and smoke-test initialization, tool discovery, scoped read/write, revocation, reconnect, and cross-agent handover. The guide is not evidence that these clients were tested.
4. Continue release hardening: backup/restore drills, dependency/license audit, measured resource/soak results, benchmarks, and release checklist.

## Known gaps

This is still a development branch, not a complete release. The unsigned Windows preview package is available, and an isolated HTTP/backup smoke passes in Windows CI. Remaining gates include real browser and MCP-client compatibility, performance and soak measurements, dependency/license review, native Agent Skills import/export, semantic multi-node merge/undo, and release hardening. Scope purge intentionally leaves its verified full-database backup in place; the owner must manage that backup's retention separately.

- 2026-11-30: Added schema v3 conflict candidates, scoped MCP reporting/listing, and owner dashboard resolution that keeps the current assertion or accepts a candidate under revision CAS. Conflicting writes and generic draft review cannot bypass owner resolution. Linux/Windows CI passed in run 42.

- 2026-11-30: Added owner-controlled pin/unpin, scoped revision feedback that never changes truth state, and MCP memory statistics. Migration v4 passed Linux and Windows CI in run 42.

- 2026-11-30: Added same-node compaction proposals from agents, bounded pending review, owner approve/reject, evidence-preserving revision creation, and CAS undo. Pinned or conflicted nodes are refused, and plans expire after 24 hours. Linux/Windows CI passed after a Clippy correction (run 46319425199).
- 2026-11-30: Added owner-triggered retention preview and apply for old superseded revisions in personal/project scopes. The preview is bounded and hash-bound; apply revalidates candidates, excludes pinned/referenced history and Master, and creates a verified database backup before deleting revisions/evidence. Linux/Windows CI passed in run 46320530495.

- 2026-11-30: Added multi-pack skill inventory, bounded pagination, metadata search, provenance/relationship display, exact-version rollback and revocation, owner audit feed, and scope purge with explicit phrase, stale-hash rejection, Master protection, and a verified full-database backup. The complete code commit passed Linux/Windows CI in run 46328636097.
- 2026-11-30: Added the Windows preview ZIP workflow with checksum and setup guide, plus explicit Cursor/Codex/Claude Code setup instructions. The Windows packaging workflow passed in run 46332417364; actual client smoke testing remains outstanding.
- 2026-11-30: Added project-scoped skill exceptions and evaluation views. Owner exceptions require a bounded evidence reference and reason, are audited/retractable, suppress only the exact skill version in that project's route, and do not alter Master state. Evaluations expose bounded useful/not-useful feedback aggregates per project.
- 2026-11-30: Added exact-duplicate graph merge for Personal/Project scopes. Owner preview is hash-bound; apply checks an exact phrase, validates a full backup, preserves evidence and pins, rewires typed edges, archives the source, and records a bounded redirect for legacy IDs. Linux/Windows CI passed in run 46332417364 after correcting the test fixture to create valid scope evidence; graph merge has no live undo.
- 2026-11-30: Project-context skill routing is optional and requires explicit Master read permission; routing content shares the serialized byte budget. No external pack or project data was activated/imported by this coding work.

- 2026-11-30: Added required fixed task categories and evidence references to skill usefulness feedback, with per-project skill/version/category summaries. Existing feedback remains readable as category `unknown`; raw task text is never stored. Linux/Windows CI passed in run 46336524395.
- 2026-11-30: Added a packaged PowerShell smoke script and Windows CI check for init, doctor, verified backup/restore-to-scratch, dashboard HTTP startup, and safe refusal of a second server on the occupied port. Linux/Windows CI and Windows packaging passed in run 46336895146.
- 2026-11-30: Implemented migration v14 for bounded inline text resources in external skill manifests and the authenticated `get_skill_resource` MCP tool. Linux/Windows CI passed in run 46338606868. Windows artifact `lke-windows-x64-3b05a8f3ff3e0b5e050a8fa6ae0fd02522a5b602` (ID 15340584777, ZIP SHA-256 `7ed482e62c029fad44b2f88ac128d787ca01162fd59d1bf23c4bd5efe3618351`) expires 2026-12-07.
- 2026-11-30: Added a Streamable HTTP integration test covering MCP initialization, `tools/list`, owner-activated synthetic text resource import, and `get_skill_resource` under explicit Personal and Master read grants. Linux/Windows CI passed in run 46340228350. This validates the pinned RMCP protocol transport, not compatibility with installed Cursor, Codex, or Claude clients.
- 2026-11-30: Added MCP resource denial coverage for a missing Master grant and exact byte-limit boundary tests. Run 46341502886 passed Linux and Windows, including the Windows preview smoke and packaging jobs. Cross-checked Cursor, Codex CLI, and Claude Code setup syntax against official docs; added CLI connection checks. Installed-client runtime compatibility remains unverified.
