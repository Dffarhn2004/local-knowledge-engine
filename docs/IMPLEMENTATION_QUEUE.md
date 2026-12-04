# Implementation queue

This queue turns the open PRD items into bounded code slices. Update docs/PROGRESS.md after each slice. The owner currently wants blind coding; verification is deferred and must stay marked NOT RUN.

## Q0 — Current branch integration hardening

**Priority:** First (completed as code on `main`; verification NOT RUN)  
**Files:** src/main.rs, src/storage.rs, src/dashboard.rs, assets/dashboard.html, migrations/0015_graph_merge_undo.sql, docs/CAPTURE_ADAPTERS.md  
**Requirements:** FR-07, FR-10, FR-14, FR-15, FR-19

- Static-traced capture CLI through grant checks, sequence CAS, and idempotency; fixed usage text; generic JSON parse errors without echoing summary contents.
- Confirmed v15 undo restore covers revisions, revision evidence, pins, edges, edge evidence, and redirect removal; added revision-count and title/hash/verification CAS guards.
- Confirmed undo compares the post-merge snapshot hash, creates a backup, audits, and refuses after intervening graph changes; 4 MiB / 10k-edge / 100-undo caps remain.
- Lexical similarity remains read-only with explicit API/dashboard heuristic labels and no merge action.
- Feature-specific checks live in docs/VALIDATION_MATRIX.md for the deferred verification stage.

## Q1 — Optional local embeddings and hybrid search

**Priority:** P1 / FR-13 (coded on `main`; verification NOT RUN)

- Local models directory under DataPaths; `lke model pack-create|install|activate|deactivate|remove|reindex|status`.
- Migration v16 stores model registry + scoped embedding vectors; manifest requires id/version/dimensions/hash/license/state.
- Provider boundary: no active model => deterministic FTS-only search; load/hash failures fall back to lexical with reason.
- Hybrid fuse of BM25 rank + cosine over a bounded local vector scan; scope filter mandatory; Master refused.
- Dashboard `/api/v1/models` shows cost before activation; no network download path exists.
- First encoder is offline `hashed_ngram_v1` packs (ADR-020); ONNX remains a future optional feature.
- Later acceptance still required: corrupt pack, incompatible dimensions, scoped search, byte budgets, resource use, fixture scores.

## Q2 — Client-specific capture adapters

**Priority:** P1 / FR-14 (coded on `main`; verification NOT RUN)

- Opt-in adapters for Cursor, Codex CLI, and Claude Code under `adapters/` plus `lke capture hook|adapter-print`.
- Hook schemas cross-checked against official docs on 2026-12-01; supported boundaries documented in CAPTURE_ADAPTERS.md / CLIENT_SETUP.md.
- Caller-supplied `LKE_CAPTURE_SUMMARY` only; `transcript_path` ignored; credentials via named env var; one write scope per hook credential.
- Stable idempotency keys; time/size checkpoint cadence; manual install/uninstall and generic CLI fallback.
- Later acceptance still required: one synthetic session per client, clean revocation, retry behavior, and resume through handover.

## Q3 — Semantic conflict and candidate review

**Priority:** P1 / FR-15 (coded on `main`; verification NOT RUN)

- Token-overlap candidates remain heuristic/read-only with shared-token “why” and revision fields.
- Migration v17 `semantic_reviews` binds pair IDs, revisions, evidence, decision text, and stale-state hash.
- Owner decisions: keep_both, mark_contradiction, author_merged. Never auto-merge from similarity.
- Verified backup before contradiction/merged graph rewrites; no silent pin moves; originals retained as provenance.
- Dashboard/API under `/api/v1/maintenance/semantic-reviews`.
- Later acceptance still required: disputed coexistence, stale refusal, pin/evidence preservation, and post-change refusal.

## Q4 — Resource-aware maintenance

**Priority:** P1 / FR-16 (coded on `main`; verification NOT RUN)

- Inventory exposed via `inventory_maintenance_limits` / `/api/v1/maintenance/jobs/limits`.
- Migration v18 `maintenance_jobs` contract: scope, batch size, progress, cancel, result summary; owner-triggered only.
- Best-effort resource policy (battery/low-memory/high-load/busy DB + marker/env hooks) with one-shot override.
- Cancel/progress checks between batches; queue and history bounds.
- Later acceptance still required: cancel before/during, contention, low-resource deferral, restart recovery, no partial corruption.

## Q5 — Optional P2 capabilities

**Priority:** P2 / FR-18  
**Decision:** Deferred for v1 usable release (ADR-022); not an accidental omission.

- **Tray/startup — DEFER:** AGENTS.md forbids automatic startup without owner authorization; SECURITY prefers no elevated service; product remains a loopback foreground process first.
- **Local inference summarizer — DEFER:** optional paid/local model risk; FR-13 already provides an offline embedding path without auto-download; a summarizer would need separate owner opt-in, model lifecycle, and threat-model coverage.
- Keep any future startup registration and model installation explicit, reversible, and owner-authorized.
- Never elevate privileges, auto-download a model, or run a summarizer without owner action.
- No fake tray/summarizer dashboard controls ship while deferred.

## W — Obsidian-inspired workspace extension

**Priority:** Next UX milestone / FR-21–FR-24 (foundation on `main`, note workflow on `codex/note-workflow`; verification NOT RUN)

**Specification:** [OBSIDIAN_WORKSPACE.md](OBSIDIAN_WORKSPACE.md)

- W1: add scoped owner notes with Markdown draft editing, revisions/CAS, search, archive, and explicit publication; keep drafts out of agent retrieval.
- W2: add stable, scoped internal links, autocomplete, unresolved/ambiguous states, outgoing links and backlinks.
- W3: add a bounded note-centric local graph, filtered global graph, click-through navigation, and explicit note-to-memory promotion with provenance.
- W4: add reviewed Markdown export and dry-run import, plus explicitly attached bounded local vault sync with visible conflicts.
- Preserve existing memory, evidence, Master Brain, and maintenance routes. The owner has deferred verification; mark each unrun gate NOT RUN.

Branch snapshot: W1 draft notes/editor/archive/CAS, W2 explicit links/suggestions/backlinks, W3 bounded note graph plus an owner-confirmed prefilled memory promotion form, and W4 CLI export/import and optional local vault polling are coded on `main`. Bundled math/media preview plugins, attachment upload, and a Windows Edge app window are also coded. `codex/note-workflow` adds published revision snapshots for agent access, autosave/recovery/conflict comparison, quick navigation, templates/daily notes and scalar frontmatter filtering. Obsidian community plugin compatibility and native WebView2 packaging remain open; browser/Windows/database acceptance checks have not run. Cargo is unavailable in this execution environment.

## Q6 — Final verification and packaging

**Priority:** Final gate  
**See:** docs/VALIDATION_MATRIX.md

- Do not run during the current blind-code phase unless the owner changes this instruction.
- After authorization, run all required Rust, audit, Windows, MCP-client, restore, and resource gates.
- Record exact commit, commands, exit codes, artifacts, and unresolved failures.
- Do not merge to main or call the product release-ready without explicit owner approval.
