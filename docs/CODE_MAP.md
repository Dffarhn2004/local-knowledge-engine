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
| CLI and process startup | src/main.rs | init, serve, doctor, project and agent commands, skill operations, capture lifecycle, export/import |
| SQLite and domain operations | src/storage.rs | schema migrations, scoped writes/reads, graph, sessions, backups, retention, conflicts, skills, merge and undo |
| Migration SQL | migrations/*.sql | ordered, checksummed schema changes; latest snapshot uses migration v15 |
| MCP transport | src/mcp.rs | loopback HTTP, tool schemas, auth/grants, bounded responses, MCP session operations |
| Owner dashboard HTTP | src/dashboard.rs | router, owner login, API authorization, CSRF and scope-protected handlers |
| Dashboard UI | assets/dashboard.html | embedded UI; graph, conflicts, skills, maintenance, merge undo, lexical similarity suggestions |
| Skill parsing and interchange | src/agent_skill.rs | Agent Skills folder validation, bounded resources, manifest conversion, import/export |
| Routing evaluation | src/routing_eval.rs, scripts/benchmark-routing.ps1 | offline fixture evaluation and Windows measurement script |
| Windows package | .github/workflows/*, scripts/preview-smoke.ps1 | workflow artifact packaging and isolated smoke procedure |

## Next file clusters

- Embeddings: start with src/storage.rs search/index contracts, src/mcp.rs search tool, Cargo.toml, ARCHITECTURE.md, and SECURITY.md. Keep the model optional and local.
- Capture hooks: start with src/main.rs, src/storage.rs session functions, docs/CAPTURE_ADAPTERS.md, docs/CLIENT_SETUP.md, and official client hook contracts.
- Semantic review: start with conflict and exact-merge operations in src/storage.rs plus the maintenance panels and routes in src/dashboard.rs and assets/dashboard.html.
- Resource-aware maintenance: inspect retention, compaction, backup, and statistics before proposing a shared job abstraction.
- Packaging: update workflow includes and docs/CLIENT_SETUP.md when a new script or guide becomes part of the Windows preview.

The source map is navigational, not evidence that the feature has passed acceptance.
