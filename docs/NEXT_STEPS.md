# Next steps for LKE

Snapshot date: 2026-12-01  
Repository: https://github.com/Dffarhn2004/local-knowledge-engine  
Working branch: main  
Note: `codex/phase-0-bootstrap` is merged; do not reopen that branch for continuation.

This is a continuation map, not a release sign-off. `main` contains substantial implementation, but code added after the last verified commit has not been fully tested. A local `cargo check --locked` on the modular tree is clean; fmt/clippy/test/CI remain deferred by owner request. Mark changed slices unverified and do not claim the current HEAD passes.

## What is already in the branch

- Native Rust executable, local SQLite storage, scoped Personal/Project/Master data, migrations through v18, MCP server, and embedded owner dashboard.
- Session start/checkpoint/end/handover through MCP, generic CLI capture, and opt-in Cursor/Codex/Claude hook adapters.
- Versioned graph import/export, external skill quarantine and lifecycle, text resources, routing evaluation, optional offline embeddings, and Windows preview packaging workflow.
- Exact duplicate graph merge with hash-bound undo; owner semantic review objects (keep both / contradiction / author merged).
- Resource-aware owner-triggered maintenance jobs with cancel/progress and best-effort deferral policy.
- A bounded text-overlap candidate panel that remains a lexical heuristic (not an auto-merge).
- A complete owner-dashboard redesign handoff is documented in [DASHBOARD_REDESIGN_BRIEF.md](DASHBOARD_REDESIGN_BRIEF.md), including feature mapping, safety guardrails, and acceptance criteria. The redesign is coded (see [DASHBOARD_FEATURE_MAP.md](DASHBOARD_FEATURE_MAP.md)); only limited browser QA against a mock server has run; QA on the real binary is NOT RUN.

The most recent broad verified CI run is older than the current branch. See [PROGRESS.md](PROGRESS.md) and [VALIDATION_MATRIX.md](VALIDATION_MATRIX.md) for the exact boundary.

## Recommended continuation order

### 1. Resume from live `main`

Before editing, read AGENTS.md, PRD.md, ROADMAP.md, docs/PROGRESS.md, this file, and [CODE_MAP.md](CODE_MAP.md). Fetch current `main` because this snapshot may be stale. Treat all code after commit e6ab871c512e8fd5cd34c8d3d5e431ebf02751fe as unverified unless progress records newer evidence.

During the blind-code phase:

- Continue on `main` (phase-0 already merged).
- Do not run build, test, formatter, audit, packaging, or CI commands until the owner asks to begin verification.
- Review source and update docs, but label every new slice as unverified.
- Keep commits small and use [skip ci] while verification is intentionally deferred.
- Do not activate external skills, load real project data, install client hooks on a machine, start on boot, publish a release, or perform destructive data operations.

### 2. P1 queue status after Q0

Q0 and FR-13–FR-16 are coded on `main` (modular tree; local `cargo check` clean; full gates NOT RUN). FR-18 tray/startup and local summarizer are **deferred** for v1 (ADR-022 / Q5); do not implement them without explicit owner authorization. Proceed to packaging/docs polish or deferred verification per [IMPLEMENTATION_QUEUE.md](IMPLEMENTATION_QUEUE.md) Q6.

Do not let heuristic similarity trigger a merge. Owner semantic review must remain explicit, evidence-backed, and stale-hash guarded.

### 3. Reconcile documentation and acceptance status

Keep [REMAINING_REQUIREMENTS.md](REMAINING_REQUIREMENTS.md) aligned with PRD.md. Distinguish “code exists” from “acceptance is verified.” Add each implementation slice, files, FR IDs, exact verification state, and next action to docs/PROGRESS.md.

### 4. Run deferred verification as a separate stage

Once the owner ends the blind-code phase, follow [VALIDATION_MATRIX.md](VALIDATION_MATRIX.md): inspect changes, run Rust quality gates, exercise migration and feature-specific paths, package Windows artifacts, then test installed clients and the target laptop. Do not describe the project as complete before those gates have actual results.

## Definition of complete

The project is not done when the backlog is empty on paper. It is done only when all P0 requirements are implemented and verified, P1/P2 decisions are documented, client compatibility and Windows operation have evidence, backups/restores and resource bounds are measured, and release artifacts have owner approval.
