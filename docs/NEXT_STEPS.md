# Next steps for LKE

Snapshot date: 2026-11-30  
Repository: https://github.com/Dffarhn2004/local-knowledge-engine  
Working branch: codex/phase-0-bootstrap  
Snapshot HEAD: ef8b6f5e2978814a516ae6936bc9450aa19d2bb5

This is a continuation map, not a release sign-off. The branch contains substantial implementation, but code added after the last verified commit has not been built or tested. The owner asked to defer builds, tests, and CI while blind coding continues. Preserve that preference for the next coding-only session, mark changed slices unverified, and do not claim the current HEAD passes.

## What is already in the branch

- Native Rust executable, local SQLite storage, scoped Personal/Project/Master data, migrations through v15, MCP server, and embedded owner dashboard.
- Session start/checkpoint/end/handover through MCP, plus explicit CLI capture commands and summary-file handling.
- Versioned graph import/export, external skill quarantine and lifecycle, text resources, routing evaluation, and Windows preview packaging workflow.
- Exact duplicate graph merge with a new hash-bound undo snapshot and dashboard controls.
- A bounded text-overlap candidate panel for owner review. It is a lexical heuristic; it is not an embedding, semantic verdict, or merge operation.

The most recent broad verified CI run is older than the current branch. See [PROGRESS.md](PROGRESS.md) and [VALIDATION_MATRIX.md](VALIDATION_MATRIX.md) for the exact boundary.

## Recommended continuation order

### 1. Resume from the live branch state

Before editing, read AGENTS.md, PRD.md, ROADMAP.md, docs/PROGRESS.md, this file, and [CODE_MAP.md](CODE_MAP.md). Fetch the current branch head because this snapshot may be stale. Treat all code after commit e6ab871c512e8fd5cd34c8d3d5e431ebf02751fe as unverified unless progress records newer evidence.

During the blind-code phase:

- Continue only on codex/phase-0-bootstrap; keep main unchanged.
- Do not run build, test, formatter, audit, packaging, or CI commands until the owner asks to begin verification.
- Review source and update docs, but label every new slice as unverified.
- Keep commits small and use [skip ci] while verification is intentionally deferred.
- Do not activate external skills, load real project data, install client hooks on a machine, start on boot, publish a release, or perform destructive data operations.

### 2. Finish the current unverified slices

Use [IMPLEMENTATION_QUEUE.md](IMPLEMENTATION_QUEUE.md) to complete the code and documentation work for:

1. FR-13: optional offline embeddings and lexical/vector hybrid retrieval.
2. FR-14: client-specific opt-in checkpoint adapters on top of the generic capture CLI.
3. FR-15: owner review for semantically related or contradictory assertions; keep similarity suggestions non-destructive.
4. FR-16: bounded, cancellable maintenance jobs and resource-aware scheduling.
5. Finish static integration review of migration v15, graph merge undo, capture commands, and the similarity panel.

Do not let heuristic similarity trigger a merge. A semantic merge needs explicit owner-authored resolution, evidence preservation, conflict handling, and stale-state rejection.

### 3. Reconcile documentation and acceptance status

Keep [REMAINING_REQUIREMENTS.md](REMAINING_REQUIREMENTS.md) aligned with PRD.md. Distinguish “code exists” from “acceptance is verified.” Add each implementation slice, files, FR IDs, exact verification state, and next action to docs/PROGRESS.md.

### 4. Run deferred verification as a separate stage

Once the owner ends the blind-code phase, follow [VALIDATION_MATRIX.md](VALIDATION_MATRIX.md): inspect changes, run Rust quality gates, exercise migration and feature-specific paths, package Windows artifacts, then test installed clients and the target laptop. Do not describe the project as complete before those gates have actual results.

## Definition of complete

The project is not done when the backlog is empty on paper. It is done only when all P0 requirements are implemented and verified, P1/P2 decisions are documented, client compatibility and Windows operation have evidence, backups/restores and resource bounds are measured, and release artifacts have owner approval.
