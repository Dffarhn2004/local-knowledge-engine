# LKE code and document map

Use this map to resume work without rediscovering the repository structure.

## Product contracts

- PRD.md — normative functional requirements FR-01–FR-20.
- ROADMAP.md — phase ordering and release gates.
- AGENTS.md — implementation, safety, and quality instructions.
- MASTER_BRAIN.md, SKILL_ENGINE.md, SKILL_MCP.md — Master knowledge and skills contracts.
- ARCHITECTURE.md, KNOWLEDGE_GRAPH.md, MEMORY_LIFECYCLE.md, MCP_SPEC.md, SECURITY.md — runtime, graph, MCP, and threat boundaries.
- docs/PROGRESS.md — actual implementation slices, verification evidence, and current gaps.
- docs/NEXT_STEPS.md — next work order.
- docs/REMAINING_REQUIREMENTS.md — FR-by-FR status.
- docs/IMPLEMENTATION_QUEUE.md — bounded coding tasks.
- docs/VALIDATION_MATRIX.md — deferred verification procedure.

## Runtime map

| Area | Main files | Notes |
|---|---|---|
| CLI and process startup | src/main.rs | composition root; init, serve, doctor, capture, model, skill, memory, graph commands |
| SQLite and domain operations | src/storage/ | split modules with stable `storage::` re-exports |
| Storage subtypes | `storage/{types,db,bootstrap,access,sessions,memory,lifecycle,graph,retrieval,master,ops,semantic,maintenance}.rs` | types/migrations/helpers; auth/projects; sessions; memory/conflicts; retention/compaction; semantic reviews; maintenance jobs; graph portability/merge; hybrid search/embeddings index; Master skills; backup/purge |
| Migration SQL | migrations/*.sql | ordered, checksummed schema changes; current latest is v18 |
| Capture hooks | src/capture/, adapters/ | opt-in Cursor/Codex/Claude bridges; never reads transcripts |
| MCP transport | src/mcp/ | loopback HTTP, tool schemas, auth/grants, bounded responses |
| Owner dashboard HTTP | src/http/ | router, automatic loopback browser session, API authorization, CSRF and scope-protected handlers |
| Dashboard UI | `assets/dashboard/` and `src/http/dashboard.rs` | embedded page assembled from seven view fragments; local CSS and ordered feature scripts are served through same-origin routes; see DASHBOARD_FEATURE_MAP.md |
| Optional embeddings encoder | src/retrieval/embedding.rs | local hashed_ngram pack format; no network download |
| Skill parsing and interchange | src/agent_skill.rs | Agent Skills folder validation, bounded resources, manifest conversion |
| Routing evaluation | src/routing_eval.rs, scripts/benchmark-routing.ps1 | offline fixture evaluation and Windows measurement script |
| Windows package | .github/workflows/*, scripts/preview-smoke.ps1 | workflow artifact packaging and isolated smoke procedure |

## Next file clusters

- Embeddings: `src/retrieval/embedding.rs`, `storage/retrieval.rs`, migration v16, CLI `lke model ...`, dashboard `/api/v1/models`.
- Capture hooks: `src/capture/`, `adapters/`, docs/CAPTURE_ADAPTERS.md, docs/CLIENT_SETUP.md.
- Semantic review: `storage/semantic.rs`, migration v17, `http/dashboard.rs`, assets.
- Resource-aware maintenance: `storage/maintenance.rs`, migration v18, dashboard jobs API.
- Packaging: workflow includes, CLIENT_SETUP.md. FR-18 tray/startup/summarizer deferred (ADR-022).

The source map is navigational, not evidence that the feature has passed acceptance.
