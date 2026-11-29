# Local Knowledge Engine — end-to-end implementation plan

Status: working plan for v0.2 implementation. The repository specifications remain normative; this plan sequences work and does not relax acceptance criteria. Keep all development on a feature branch until the owner reviews it. Do not push, merge, release, install startup behavior, import external skills, or ingest real project data without the required authorization.

## Product outcome

Deliver one Windows-first, local Rust executable that stores a bounded, evidence-backed knowledge graph in SQLite and exposes the same scoped store to Cursor, Codex, and Claude Code through authenticated MCP. Include a real local dashboard and an offline Master Brain starter registry. Keep Master, Personal, Project, and Experience planes separate. Do not claim that 305 planned catalog topics are installed; the bundled baseline contains 15 original draft candidates that require owner review before activation.

## Work sequence and gates

| Track | Work | Exit evidence |
|---|---|---|
| A. Repository and environment preflight | Read repository instructions/specs, inspect branch/status, confirm Windows and Rust toolchains, map requirements to tests. | Clean starting branch; recorded tool versions, current progress, acceptance map, and blockers. |
| B. Phase 0 — bootstrap and seed validation | Minimal Cargo package, locked dependencies, typed errors, CLI skeleton, embedded seed fixtures, deterministic canonical hashing, manifest/reference/size validation. No network fetch or activation. | Catalog has 305 unique IDs, starter has 15 unique IDs, all starter/reference/source IDs resolve as required, hashes stable across runs, negative fixtures rejected. `fmt`, `clippy`, `test`, and release build have actual recorded results. |
| C. Local configuration and identity | Windows LocalAppData data layout, safe config parsing, owner token generation/storage, project and agent registration primitives, redacted diagnostics. | Fresh init creates required directories/config once; invalid config and duplicate instance fail safely; secrets never appear in logs/arguments/repository. |
| D. Phase 1 — SQLite graph core | Versioned migrations; foreign keys on every connection; WAL; serialized bounded writer/read workers; scopes/projects/agents; nodes/revisions/evidence/edges; CAS and idempotency; FTS5; bounded retrieval and quotas. | FR-01–05, FR-08, FR-11, FR-12 core acceptance; rollback, stale-write, duplicate-retry, cross-scope, traversal-limit, and crash tests pass. No mock persistence. |
| E. Master Brain registry and offline init | Dedicated Master tables, immutable skill revisions, packs/sources/reviews, planned catalog targets, transactional seed, owner review/activation state, metadata FTS. | MB-01–06 foundation; second init is idempotent; Master cannot be mutated by project/experience writes; draft skills are visible as review-required and inactive; no upstream download. |
| F. Phase 2 — MCP and handover | Official Rust MCP SDK integration; loopback-only HTTP and strict Host/Origin checks; per-agent scoped tokens; project resolution; memory and skill read/write tools; sessions/checkpoints/handover; bounded serialized context; deterministic skill router. | FR-06, FR-07, FR-20 and MB-07–11 protocol tests pass; unauthorized/revoked/incompatible skills never route; byte cap includes envelope; real Cursor, Codex, and Claude smoke results recorded separately. |
| G. Phase 3 — local dashboard | Embedded assets and same-process API; owner session and CSRF; Master/project views, search, pagination, graph expansion, details/evidence/revision timeline, review and maintenance status. | FR-09 and MB-12 UI/security gates pass against real fixture DB; maximum 200 nodes/400 edges by default; no full graph load, external CDN, or unsafe HTML injection. |
| H. Phase 4 — lifecycle and governance | Conflict workflow, structural compaction plan/apply/undo with CAS, reviewed semantic proposals, retention tiers, quota-blocked behavior, bounded maintenance, backup/restore validation, import dry-run/quarantine, license review, activation/revoke/rollback, audit. | FR-10–11, FR-15–16, FR-19 and MB-13–14 tests pass; stale plans reject; evidence/pins survive; failures roll back; restore into scratch validates integrity before any confirmed swap. |
| I. Optional capability tracks | Only after core gates: offline embeddings and hybrid retrieval; opt-in hooks/adapters; external skill imports pinned to immutable revisions and reviewed for license, security, version, and compatibility. | Each optional feature has an explicit off-by-default path, no regression when disabled, measured resource/relevance results, owner approval for source activation, and no script execution. |
| J. Phase 7 — Windows hardening and release candidate | Windows x64 build/package, permissions, instance lifecycle, resource and soak tests, dependency/license audit, backup/restore drill, client setup docs, threat-model regression, operator uninstall/rollback. | Every P0 gate passes on Windows; actual benchmark report and client matrix; all unrun items labeled; owner reviews release, startup, license, and distribution decisions before publication. |

## First usable vertical slice

Prioritize a trustworthy slice over a polished mock: `lke init` validates and seeds a local database; `lke doctor` checks schema/integrity and reports missing setup; one registered synthetic project can write and retrieve scoped facts with evidence; one authenticated MCP client can read scoped context and record a checkpoint. Do not expose `serve` as complete until auth, scope checks, bounded responses, and loopback protections exist. The dashboard follows real storage, not before it.

## Definition of done for every slice

1. State acceptance IDs, scope, dependencies, expected positive/negative tests, and data/security implications before editing.
2. Implement the smallest real slice; retain safe Rust and explicit bounds; do not add optional services, external skill content, telemetry, or unrelated refactors.
3. Run actual applicable commands from `AGENTS.md`; capture exit codes and concise evidence. If a tool/platform is missing, record `BLOCKED`/`NOT RUN`, never infer success.
4. Inspect the diff for scope leaks, secret exposure, unbounded work, panic-prone input paths, inaccurate docs, and generated artifacts.
5. Update `docs/PROGRESS.md` with date, branch/commit if one exists, acceptance IDs, changed files, exact checks and outcomes, blockers, and next action.
6. Keep changes local and reviewable. No push, merge, release, external import activation, real-data ingestion, destructive purge, or startup installation without authorization.

## Current first-slice checklist

- [x] Public repository cloned into a local working directory; work isolated on `codex/phase-0-bootstrap`.
- [x] Canonical instructions and v0.2 specifications reviewed; no implementation files existed at the inspected branch head.
- [x] Preliminary structural checks of the three JSON seed manifests: 305/305 catalog IDs unique; 15/15 starter IDs unique and present in catalog; source IDs unique; starter relation targets resolve; all starter entries are text-only; declared per-domain counts match observed entries.
- [x] Isolated work on `codex/phase-0-bootstrap`; remote `main` remains untouched and the feature branch is available for CI/review.
- [x] Implemented the first Rust Phase 0 slice locally: typed seed structures/errors, embedded offline manifests, bounded structural validation, canonical SHA-256 bundle fingerprint, CLI validation command, and positive/negative unit tests.
- [x] Added a Linux/Windows CI workflow with a pinned checkout action; remote runner verification is pending.
- [x] Resolve a Cargo lockfile on Windows stable Rust 1.100.1 (21 packages, constrained by declared MSRV 1.85); lockfile is now included in the feature branch.
- [x] Phase 0 formatter, clippy, unit tests, release build, and seed validation passed on Linux and Windows in remote CI (run 46303855993; repeated on later Phase 1 revisions).
- [x] First Phase 1 vertical storage slice implemented: SQLite schema, scoped writes/search/review/relations, offline Master registry, and backup creation.
- [ ] Complete Phase 1 test coverage and lifecycle gates; quota hardening currently has a compiler fix in progress after run 46308626254 identified a missing `LkeError::Quota` variant.
- [ ] Implement MCP/handover, dashboard, restore, governance lifecycle, Windows packaging, and release acceptance evidence.

## Current execution status

Development continues on `codex/phase-0-bootstrap`; `main` remains unchanged and no release has been created. The local execution environment has no Rust toolchain, so compilation and tests are verified by the repository's Linux/Windows GitHub Actions workflow.

- The v1–v5 storage, MCP, session, dashboard, conflict, pin/feedback, and same-node compaction slices passed Linux and Windows CI in run 46319425199. Schema v6 retention preview/apply passed Linux and Windows CI in run 46320530495.
- Schema v7 owner-reviewed starter skill activation and active-only MCP routing/feedback is implemented in the working branch. Its CI is pending; do not treat this slice as verified until the workflow completes.
- The implementation uses only synthetic fixtures. No external skill packs, real project data, client configuration edits, or startup hooks have been applied.
- Actual browser and Cursor/Codex/Claude Code compatibility, import/license governance, skill activation/routing, Windows installer packaging, and benchmark/release gates remain open.

Continue with the next unfinished P0 requirement after CI feedback. Keep feature work isolated; do not merge to `main`, publish a release, install startup behavior, activate skills, or ingest real user data.
