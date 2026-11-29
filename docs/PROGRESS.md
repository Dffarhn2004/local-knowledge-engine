# Development progress

Status: Phase 0 is complete; Phase 1 is actively being implemented on `codex/phase-0-bootstrap`. The worktree runner became unavailable, so edits and commits are being made directly to this isolated public GitHub branch. The default branch remains unchanged.

| Phase | State | Evidence |
|---|---|---|
| Specification and seed review | Complete | v0.2 requirements, roadmap, security, lifecycle, MCP and Master Brain docs reviewed; offline manifests validated. |
| 0 Bootstrap | Complete | CI run 46303855993 passed on Linux and Windows; later runs also passed formatter, clippy, tests, release build and embedded seed validation, including run 46309964679 for scratch restore. |
| 1 Local storage and Master Brain | In progress | SQLite migration, WAL/foreign keys, owner token, scoped project/personal memory, evidence/revisions, CAS/idempotency, FTS, review, edges, backups and offline seed registry are implemented. Commit `623eadfd026800b6e051b426738b0504091067c0` adds the missing quota error variant and stronger bounded input checks; renewed CI is pending. |
| 2 MCP and handover | In progress | Official rmcp Streamable HTTP endpoint, bearer authentication, Host/Origin validation, request/body/rate bounds, scoped memory tools, Master read grant, and agent credential CLI are implemented. Session tools and real client smoke tests remain. Writes now use the authenticated agent ID for idempotency, and tool outputs include request IDs and bounded evidence provenance. |
| 3 Dashboard | Not started | Embedded local UI, owner session/CSRF and bounded graph views remain. |
| 4 Lifecycle and governance | Partial foundation | Audit, budgets, backup verification, and non-destructive restore-to-scratch are implemented. Conflict workflow, compaction, retention, import quarantine, license review, and full activation/rollback remain. |
| Optional and release hardening | Not started | Offline embedding, adapters, Windows packaging, resource/soak tests and release checklist remain. |

## Latest verified checks

- Commit `8081e78d1ffbc9a2069b49fddcae9bbd788066ba`, CI run 46308120436: Linux and Windows passed formatting, clippy, tests, release build, and `lke validate-seeds`.
- Commit `1b96270847fbd66d3e6de7bcc0926a9aa37d1575`, CI run 46308362485: succeeded after adding Master Brain browse/search; Linux and Windows jobs completed successfully.
- Commit `2bde9797a24972137ddc68a57bc56a2556704dfd`, CI run 46309964679: Linux and Windows passed format, clippy, all tests (13), release build, and embedded seed validation.
- Commit `6bdd3998c512421ba4d97b6bc54f81fc7dac1d92`, CI run 46308626254: failed in clippy/build on both platforms because `LkeError::Quota` was used but not declared. The formatter commit `9b828b3629d1c66b16614c0364871a32f62ff2b6` includes that same source; the enum fix below is not yet verified.
- Local Rust runner is unavailable. Remote GitHub Actions is the only compiler/test evidence; no client smoke test has been performed.

## Work log

- 2026-11-30: Reviewed repository instructions and the v0.2 implementation specifications on the isolated branch.
- 2026-11-30: Added offline seed validation and verified 305 catalog entries, 15 starter skill candidates and 15 sources.
- 2026-11-30: Implemented SQLite initialization, transactional seed insertion, scoped projects/memories, evidence and immutable revisions, optimistic concurrency, idempotent writes, bounded FTS search, owner review, same-scope graph edges, Master registry search, and verified backup creation.
- 2026-11-30: Added project listing/worktree alias registration, storage/audit/idempotency budgets, sensitive-value rejection, stricter write validation, quota error type, and regression tests for CAS, relations, aliases, backup/restore, secret rejection, and node cap. The first restore preview test is included in the current CI run. Windows CI caught a path-prefix assertion mismatch caused by canonical Windows paths; the test now canonicalizes its expected scratch path. New CI is pending; formatting CI caught invalid separator/NUL literals and they are corrected in the current changeset.
- 2026-11-30: No project/user memories were imported. Bundled skill candidates remain inactive and review-required; no external skill source was activated.

## Next actions

1. Rerun Linux/Windows CI after connecting credential verification to the CLI.
2. Run remote CI for migration upgrade, credential hash/scope/revoke, storage quota, CAS/idempotency, aliases, relations, backup and scratch restore.
3. Implement authenticated session/checkpoint/handover tools and exercise SDK protocol requests.
4. Extend lifecycle governance with conflict handling, bounded compaction, retention, and import quarantine; then build the dashboard.
5. Update this file with the actual commit and CI outcome after each slice.

## Known gaps

The feature branch is not a usable complete application yet. MCP, client compatibility, dashboard, session lifecycle, bounded compaction, retention, import quarantine/license workflow, packaging and release hardening are unfinished. Never treat these as complete until implemented and exercised.
