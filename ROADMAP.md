# Phased delivery plan

Do not implement everything at once. Each phase has dependencies, exit evidence, tests and rollback. Track work in docs/PROGRESS.md with commit references and actual commands/results. P0 requirements must all pass before production-ready claim.

| Phase | Scope and deliverables | Exit gate |
|---|---|---|
| 0 | Bootstrap Rust package, lockfile, CI/local checks, docs, CLI stub, fixture generator | release build Windows or explicit blocker; fmt/clippy/test; dependency review |
| 1 | Config/data-dir, auth, SQLite migrations, scoped CRUD, revisions, evidence, idempotency, FTS, bounded traversal, quotas, backup/restore base | FR-01–05,08,11,12 core tests; scope and crash tests; no fake storage |
| 2 | MCP SDK integration, strict schemas, scoped credentials, sessions/checkpoints/handover, client setup docs | protocol test + real Cursor/Codex/Claude smoke evidence; FR-06,07,20 |
| 3 | Embedded dashboard, graph explorer, revision/evidence inspector, correction, pin, conflict and maintenance views | real data UI, auth/origin/CSRF/XSS tests, pagination and graph caps; FR-09,19 |
| 4 | Structural compaction, semantic proposals, CAS apply/undo, conflict handling, scheduler/retention and quota enforcement | FR-10,11,15,16 tests including failure injection and pinned pressure; no data loss |
| 5 | Optional offline embeddings, hybrid ranking, incremental indexing, model lifecycle | model disabled fallback, explicit install, model version tests, benchmark retrieval quality; FR-13 |
| 6 | Opt-in capture adapters, safe session hooks, scoped import/export, telemetry-free analytics | FR-14,17; verify client versions, no transcripts by default; conflict and privacy regression |
| 7 | Windows release hardening, long soak, restore drill, packaging, documentation, optional startup/tray | all P0 + benchmark report + security checklist; owner approval before startup or real data; FR-18 optional |

## Implementation slices
Phase 0: create Cargo project, CI or local PowerShell gates, define typed domain errors, test fixture seed. Phase 1: migrations -> repository transaction actor -> project registration/grants -> node/revision/evidence -> edges/redirects -> FTS and BFS -> backup/restore and quota. Phase 2: auth router -> tool schemas -> MCP initialization -> read tools -> write tools -> session flow -> client smoke. Phase 3: owner auth -> API -> asset embedding -> graph/details -> maintenance UX. Phase 4: dedup -> plan/validate/apply -> undo -> decay/prune -> scheduler -> fault tests. Phase 5: model registry -> lazy worker -> vector storage -> rank fusion -> benchmark. Phase 6: adapter capability probes -> explicit checkpoint hooks -> import/export -> audit review. Phase 7: Windows resource tests, installer-free release, owner signoff.

## Milestone definition of done
Implementation and tests committed together; no placeholder TODO for core invariant; docs and schemas match code; tests actually run with output recorded; lint clean; dependency audit; security invariants; measured performance when applicable; reviewer or separate agent examines diff and negative cases. If tool unavailable, mark BLOCKED and proceed only with independent work. No autonomous expansion of scope, no hidden retries forever, no destructive cleanup to green tests.

## Release operations
Tag only after gates and owner authorization, record checksums and third-party notices; do not publish public package or add license until decision. Roll back binary with schema compatibility or restore verified pre-migration backup; document downgrade policy (normally refuse older schema-incompatible binary). No real project ingestion until owner confirms project grants and backup policy.

## v0.2 roadmap extension (normative)
Phase 0 additionally validate seed schemas, original starter, 305 target catalog and 15 starter IDs, source manifests and deterministic hashing; test relationships/pending refs. No external import. Phase 1 additionally implement Master/Personal/Project/Experience separation, registry, offline idempotent seed and owner-approved baseline activation, metadata FTS. Phase 2 additionally add skill MCP contract, deterministic routing, combined context cap, client smoke with same skill revision. Phase 3 add master graph/catalog/detail/source/review UI and real counts. Phase 4 add import dry-run, quarantine, license review, version activation/revoke/rollback, master quota, scoped exception and audit. Phase 5 optional semantic routing and embeddings. Phase 6 audited external packs, optional native export and outcome eval; LKE now has constrained single-skill and batch-folder-to-quarantine-manifest converters for text-only resources, while full YAML/layout import and capture adapters remain. Phase 7 benchmark and release gates MB-01–MB-14 according to priority. Master Brain is P0 from first usable release. Wave 0 authored starter only; expand by reviewed wave, not 305 blind downloads.
