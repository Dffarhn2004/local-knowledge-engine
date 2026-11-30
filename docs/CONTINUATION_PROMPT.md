# Prompt for the next coding session

Copy this prompt into the next session after opening the repository:

~~~text
Continue Local Knowledge Engine (LKE) from the public GitHub repository:
https://github.com/Dffarhn2004/local-knowledge-engine

Work on branch codex/phase-0-bootstrap. First fetch its live HEAD; the 2026-11-30 handoff snapshot was ef8b6f5e2978814a516ae6936bc9450aa19d2bb5. Read AGENTS.md, PRD.md, ROADMAP.md, docs/PROGRESS.md, docs/NEXT_STEPS.md, docs/REMAINING_REQUIREMENTS.md, docs/IMPLEMENTATION_QUEUE.md, docs/CODE_MAP.md, and docs/VALIDATION_MATRIX.md before editing.

The owner explicitly wants blind coding to continue. Do not run build, tests, formatter, audit, benchmark, packaging, or CI commands until the owner asks to start verification. Do not ask routine clarification questions. Make bounded code changes on the feature branch, keep main unchanged, mark every unverified change as NOT RUN, and record it in docs/PROGRESS.md. Use [skip ci] in coding-phase commit messages.

Start with Q0, then continue through the P1 items in docs/IMPLEMENTATION_QUEUE.md:
- optional offline local embeddings and hybrid search (FR-13);
- client-specific opt-in capture hooks on top of the generic CLI (FR-14);
- owner-reviewed semantic conflict/candidate resolution without automatic similarity merges (FR-15);
- bounded cancellable resource-aware maintenance (FR-16).

Current code includes migration v15 exact graph-merge undo, explicit capture CLI lifecycle and handover discovery, and bounded lexical similarity suggestions. These changes were not built or tested. Do not claim they compile or pass. The last broad passing CI run was on older commit e6ab871c512e8fd5cd34c8d3d5e431ebf02751fe; see docs/PROGRESS.md. Keep lexical similarity labeled as a heuristic, and preserve owner approval, project isolation, evidence, pin, backup, and CAS guarantees.

Do not activate external skill packs, ingest real project data, install hooks on the user's computer, enable startup behavior, merge to main, or publish a release. The owner will handle final verification after the code backlog is ready.
~~~
