# Knowledge graph — canonical data and retrieval

## 1. Model
Directed typed property graph persisted in SQLite; logical node ID stable across revisions. Distinguish identity (project, feature, module, component, concept, file_ref, symbol, dependency, decision, requirement, issue, root_cause, solution, test_result, preference, session_summary, task, fact) from evidence and current assertions. Every node offers text (title/content/structured fields), graph (typed incoming/outgoing relationships), optional vector (embedding per revision and model). No embedding field when not generated; graph remains fully usable.

Edge vocabulary: contains, uses, depends_on, implements, satisfies, violates, affects, caused_by, resolved_by, verified_by, relates_to, documents, supersedes, contradicts, derived_from. Validate allowed endpoint types (e.g. issue resolved_by solution, solution verified_by test_result, feature implements requirement); document mapping and inverse display labels. Direction meaningful; relates_to symmetric canonical endpoint ordering. Weight [0,1] is ranking hint, not truth probability. Edge carries provenance and lifecycle state.

## 2. Logical schema (normative fields; implement migrations and indexes)
All IDs UUID strings or equivalent stable IDs; UTC integer epoch milliseconds. All SQL parameterized. Validate enum constraints, bounds and not-null at DB/app boundary.
| Table | Fields / constraints |
|---|---|
| scopes | id PK, kind global/project, name, created_at; exactly one global |
| projects | scope_id PK/FK scopes, canonical_root unique, repo_fingerprint optional, default_branch, created_at, archived_at |
| project_aliases | canonical_root PK, scope_id FK, worktree_id, verified_at |
| agents | id PK, label, client_type, token_hash, revoked_at, created_at, last_seen_at |
| agent_grants | agent_id + scope_id PK, read/write/maintenance flags; no global write unless owner-granted |
| nodes | id PK, scope_id FK, type, canonical_key, current_revision_id FK nullable during creation, state, pinned, importance, last_access_at, access_count, created_at, updated_at; UNIQUE(scope_id,type,canonical_key); UNIQUE(id,scope_id) |
| node_revisions | id PK, node_id FK, revision_no, title, content, attrs_json, normalized_hash, verification_status, author_agent_id, branch, commit_sha, valid_from, valid_to, created_at; UNIQUE(node_id,revision_no) |
| evidence | id PK, scope_id FK, kind, source_ref, source_hash, commit_sha, observed_at, excerpt_redacted, agent_id; never raw secrets |
| revision_evidence | revision_id + evidence_id PK, relation supports/refutes/derived_from |
| edges | id PK, scope_id, source_id, target_id, relation, qualifier_key, weight, state, created_at, updated_at; composite FKs(source_id,scope_id),(target_id,scope_id) to nodes; unique scope/source/target/relation/qualifier |
| edge_evidence | edge_id + evidence_id PK |
| node_redirects | scope_id + source_id PK, target_id FK, created_at; same-scope node FKs, no self-redirect, bounded chain and cycle check |
| conflicts | id PK, scope_id, fact_key, candidate_revision_ids via child table, state, opened_at, resolved_at, resolution_evidence |
| sessions | id PK, scope_id, agent_id, branch, start_commit, end_commit, status, started_at, last_checkpoint_at, ended_at |
| checkpoints | id PK, session_id FK, sequence_no, compact_summary_json, created_at; UNIQUE(session_id,sequence_no) |
| embeddings | revision_id + model_id PK, dimension, encoding, vector_blob, input_hash, created_at |
| jobs | id PK, type, scope_id, status, priority, attempt, not_before, lease_until, input_json, last_error_code, created_at |
| operations | id PK, agent_id nullable, scope_id, type, idempotency_key, request_hash, result_ref, created_at; UNIQUE(agent_id,scope_id,idempotency_key) with nonnull actor key |
| compaction_plans | id PK, scope_id, input_revision_snapshot, proposal_json, status, expires_at, applied_operation_id |
| audit_events | id PK, operation_id, scope_id, action, object_id, before_revision_id, after_revision_id, actor_id, created_at, metadata_json (bounded) |
| schema_migrations | version PK, checksum, applied_at |
| node_fts | FTS5 index of active title/content/tags with node mapping; update in same write transaction |

Implement conflict candidate and evidence scope validation through composite FKs or transactional checks (with tests). Current revision must belong to its node. Archive and purge must honor FK references. Use separate archive tables only if profiling justifies; logical archive status initially. Index scope+state+type, current revision and hash, both edge directions+relation+state, jobs status/not_before, revisions node/sequence, evidence source/commit. Do not index every JSON field. FTS external-content consistency must be verified or use ordinary FTS table maintained transactionally.

## 3. Canonical identity and temporal assertions
Canonical_key is stable domain identity (e.g. payment.gateway or issue:<tracker-id>), not hash of prose; normalize case only where appropriate. Code symbols use repo-relative path+qualified symbol, no full absolute path in responses. Facts with same subject/predicate/qualifier but different values are candidates for conflict or update, not necessarily duplicate. Branch/commit validity is explicit. Unknown scope applicability is labeled; never assert branch-independent fact from one branch without evidence. Git rename/worktree mappings require verification and explicit aliases. Project IDs do not change if remote URL changes.

Example (fictional):
```json
{"type":"fact","canonical_key":"payment.gateway","title":"Payment gateway","content":"The project uses Midtrans","attrs":{"subject":"payment","predicate":"gateway","value":"midtrans"},"branch":"main","commit_sha":"<observed commit>","verification_status":"observed","evidence":[{"kind":"git_file","source_ref":"config/services.php","source_hash":"<hash>"}]}
```

## 4. Retrieval
1. Authenticate grant and resolve explicit project ID. Query branch/commit context if known.
2. Build candidate sets from exact identity, FTS5, optional semantic top-k. Escape/tokenize FTS query; handle no hits. Default each candidate pool 50, hard cap 200.
3. Combine rankings using reciprocal rank fusion RRF = sum(1/(60+rank)); optional absent rank contributes 0. Normalize combined score into [0,1] before weighted rerank.
4. Expand relevant seed graph via bounded BFS depth 2, allowed relations, active state and scope. Use visited set, stable ordering, max 1000 visited. Cycles legitimate except redirects. No global graph scan.
5. Rerank with proposed formula 0.55 normalized retrieval + 0.20 graph relevance + 0.15 evidence quality + 0.10 recency/importance; weights configurable and benchmarked. Exact match and pinned constraints receive bounded boost, not automatic unrelated injection.
6. Select results under max_items and UTF-8 byte limit, dedup revision IDs, include source refs/status and relevant edge summaries. Explicitly indicate truncation. Archived and disputed claims omitted by default; when requested label separately and never blend into verified facts.
7. Return compact response, record aggregate access count asynchronously in bounded/coalesced form (failure does not invalidate retrieval).

Vector option: normalized float32 initially, cosine/dot via Rust, no embeddings for secret/quarantined/archived content by default. Store model fingerprint, dimension, input hash; never compare different models. Rebuild incrementally on model change, retain keyword fallback. Exact scan for small corpora only; benchmark before introducing ANN, quantization or graph database. Model download is explicit and checksum-verified.

## 5. Invariants and tests
No cross-scope edges; no dangling refs; stable IDs and monotonic revision numbers; one current revision; no redirect cycles; no duplicate active edge; FTS reflects active revision; archived nodes excluded from default retrieval; conflicted values not silently resolved; pinned nodes not auto-pruned; evidence remains traceable after merge/rollback; scope guard applies to every list/search/export endpoint. Test cyclic, dense, disconnected, stale, malformed and 100k-node synthetic graphs. PageRank/community detection are optional only if measured retrieval benefit.

## 6. Exact-duplicate graph merge and redirects

The current graph merge is owner-triggered and limited to exact active duplicates in Personal or Project scope. Equality requires identical node type, title, content hash, and verification class. Master, open-conflict nodes, pending compactions, and nodes already participating in redirects are excluded. Preview hashes cover both nodes, their current revisions and verification, incident typed edges and edge evidence, revision evidence, and pins; apply rechecks the hash and takes a verified full-database backup before mutation. Evidence is preserved while edges are rewired/deduplicated; source pins transfer to the target, and old IDs resolve through scoped `node_redirects` (maximum 16 hops with cycle detection). Semantic merge and live undo remain unavailable.

## 7. Master graph extension
See MASTER_BRAIN.md and SKILL_ENGINE.md for Skill/Pattern/Principle/AntiPattern/Checklist/Technology/Source/Pack/Capability/Domain/VersionConstraint and typed edges. Separate skill registry tables; plane discriminator in read projections. No cross-scope FK in project edges, no dangling related targets (pending catalog refs). Project skill usage/exception is scoped association table, not project-to-master mutation. Master versions immutable and active pointer transactional. Only active reviewed compatible skill participates in default retrieval.
