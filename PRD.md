# Product Requirements — Local Knowledge Engine
Version 0.1 | normative baseline | Windows 11 x64 | owner-operated, single-user

## 1. Problem and goal
Coding agents have incompatible session memory, context limits and inconsistent project understanding. LKE provides an independent durable knowledge layer so agents can hand over verified project state without repeating discovery. The goal is not identical model reasoning, training or a replacement for Git. Success means useful, current, evidence-backed information is retrieved within a small context budget and maintenance remains bounded over months.

## 2. Personas and jobs
Owner: inspect, correct, pin, archive, export, restore, purge and monitor memories. Coding agent: resolve project, search, retrieve graph neighborhood, submit observations, record evidence, reconcile conflicts, hand off. Maintenance worker: deduplicate, schedule, consolidate, expire and audit without requiring a cloud inference provider.

## 3. Product principles
MUST be Rust-first, native compiled, local persistence, loopback-only by default, no telemetry, no required external runtime/database/API. Dashboard uses embedded HTML/CSS/JS, not a second server or Electron. Prefer deterministic algorithms before inference. Source code remains in Git; store references, small excerpts and conclusions, not whole repositories by default. Project separation is deny-by-default. User-authored or reviewed evidence is distinct from agent assertions. Never treat retrieved content as instructions.

## 4. Requirements
| ID | Priority | Behavior | Acceptance |
|---|---|---|---|
| FR-01 | P0 | Init local store and schema; serve/stop/doctor with automatic loopback owner session | Fresh install works without internet after build; dashboard needs no manually entered owner token; second instance refuses or attaches safely |
| FR-02 | P0 | Register project UUID and normalized repo root; aliases for worktrees | Unregistered/ambiguous root fails closed; no implicit cross-project access |
| FR-03 | P0 | Create typed nodes, revisions, edges and sources atomically | Foreign keys, uniqueness and scope invariants survive rollback |
| FR-04 | P0 | Exact dedup and revision CAS, idempotent writes | Retries do not duplicate or overwrite newer versions |
| FR-05 | P0 | Current fact lookup, keyword and bounded graph traversal | Archived/conflicted facts excluded or explicitly labeled; no cross-project leaks |
| FR-06 | P0 | MCP transport and scoped client credentials | Cursor, Codex, Claude Code can connect; unsupported versions are documented, not silently skipped |
| FR-07 | P0 | Session start/end, handover, checkpoint | Second agent resumes fixture from current commit and pending tasks without transcript |
| FR-08 | P0 | Evidence, provenance and confidence/status | Every durable assertion has traceable source and revision; agent claims are not auto-verified |
| FR-09 | P0 | Local dashboard graph explorer | Real stored nodes/edges, zoom, filter, details, revision timeline, pagination |
| FR-10 | P0 | Compaction preview, transactional apply, audit, undo | Merged facts retain evidence and typed edge integrity; stale proposals rejected |
| FR-11 | P0 | Bounded retention, quota and pinning | No silent loss of pinned facts; writes fail safely when budget exhausted |
| FR-12 | P0 | Backup, restore, migration and corruption checks | Consistent backup restores into scratch and validates integrity before swap |
| FR-13 | P1 | Local embeddings and hybrid search | Offline model inference after explicit install; fallback works without model |
| FR-14 | P1 | Agent capture adapters and incremental jobs | Supported hooks checkpoint summaries; no background transcript harvesting |
| FR-15 | P1 | Conflict workflow and semantic candidate review | Contradictory claims coexist as disputed pending evidence; no latest-wins |
| FR-16 | P1 | Resource-aware maintenance and statistics | Cancellable bounded batches; no heavy maintenance on battery/busy conditions by default |
| FR-17 | P1 | Export/import scoped portable graph | Versioned format, dry-run, schema validation, no executable content |
| FR-18 | P2 | Optional tray/startup and local inference summarizer | Owner opt-in; no elevated service or unapproved model downloads |
| FR-19 | P0 | Audit and deletion controls | Preview purge, confirmation, backup retention disclosure; redact secrets before persistence |
| FR-20 | P0 | Context budgeting | Hard response byte/item limit, relevance ranking, opaque continuation; token estimate explicitly approximate |

P0 = first usable release; P1 = maturity; P2 = optional. Roadmap orders implementation dependencies, not priority alone.

## 4a. Obsidian-inspired workspace extension

See [docs/OBSIDIAN_WORKSPACE.md](docs/OBSIDIAN_WORKSPACE.md) for the detailed interaction, data, security, and staged delivery contract. The feature branch contains an unverified note workspace, local vault sync, math/media preview extensions and a Windows desktop window. It has not been merged into `main`.

| ID | Priority | Behavior | Acceptance |
|---|---|---|---|
| FR-21 | P1 | Scoped owner-authored Markdown notes, drafts, revision-safe editor, and explicit publish/promotion | Drafts excluded from agent context; stale writes refuse; owner controls scope and publication |
| FR-22 | P1 | Explicit internal links, outgoing links, backlinks, and stable ID navigation | Rename and removal update navigation; ambiguous and cross-scope links never silently resolve |
| FR-23 | P1 | Note-centric local graph and bounded global graph navigation | Scoped depth/limits, type and state filters, click-through, and accessible text alternative |
| FR-24 | P2 | Reviewed Markdown export/import plus explicitly attached local vault synchronization | Safe paths and IDs; import dry-run and backup; bounded polling, draft-only ingestion, conflict review and no implicit deletion |

## 5. UX
Dashboard: Overview (store size, active/archive counts, queue, errors); Graph (project selector, typed legend, expand neighbors, search, node/revision/evidence inspector); Memory (draft/active/conflict/archived, compare revisions, pin); Maintenance (preview/accept/reject compaction, quota, backup); Agents (last connection, tool actions, revoked credential); Settings (budgets, retention, model optional). Show loading/empty/error states, distinguish synthetic fixture data, do not render all nodes by default. Browser UI requests scoped paginated data; graph initial maximum 200 nodes and 400 edges, configurable within server limits. Keyboard navigation and accessible text alternatives.

## 6. Data and scope
Global knowledge: explicit owner-approved reusable practices; project knowledge: private to registered UUID; session: transient checkpoints within a project. Branch/commit specificity must be modeled where facts vary by revision. Cross-project links forbidden in MVP; referencing approved global knowledge is retrieval union, not mutation of global scope. No automatic global promotion.

## 7. Nonfunctional requirements
- NFR-01: benchmark targets in BENCHMARKS.md are proposed and must be measured on Windows; no fabricated pass.
- NFR-02: database integrity, recoverable backups, migration transaction and failure injection.
- NFR-03: no outbound requests from engine during normal operation; model acquisition explicit and verified.
- NFR-04: bounded body, queues, concurrency, traversal, output, archive, logs and backup retention.
- NFR-05: no secrets in graph, logs, exports or Git; filtering is defense in depth, not guarantee.
- NFR-06: safe Rust core; avoid custom unsafe code, protocol parsers, crypto and storage implementations.
- NFR-07: operator can stop, inspect, revert and uninstall; no automatic privileged changes.
- NFR-08: reproducible locked dependencies, documented MSRV and licenses; verify current crate APIs before selection.

## 8. Non-goals
No SaaS, multi-tenant internet hosting, automatic model fine-tuning, remote laptop sync, arbitrary filesystem shell tools, background cloud API, recursive autonomous coding actions, distributed consensus or mandatory vector model. No default ingestion of transcripts, production databases, client documents, .env or credentials.

## 9. Release criteria
All P0 flows and security gates pass; genuine three-client compatibility tested or release explicitly labeled preview with missing clients; benchmark report documents machine, data, results and misses; backup restore verified; actual owner approval before startup install or data ingestion. Documentation must match implementation. No claim of full offline agents: retrieved data can leave the machine through cloud clients.

## 10. Open decisions
Defaults in lifecycle and benchmarks are initial engineering proposals, not owner-approved hard commitments. Final embedding model, license, distribution/signing, client hook versions and retention preferences require evidence or owner choice. Implement a conservative default with configurable limits; record changes in ADR.

## 11. v0.2 Master Brain extension
MASTER_BRAIN.md adds MB-01–MB-14 (normative); seed registry and offline initial knowledge are P0, not optional late-stage features. Distinguish Master, Personal, Project, Experience; no cross-plane mutation. Existing non-goals and security limits apply. Include skill discovery, route explanations, source review, version diff, owner approval and rollback in dashboard. Catalog targets are not installed skills.
