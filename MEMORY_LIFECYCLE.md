# Memory lifecycle and compaction

## 1. Core contract
Memory is not an append-only transcript. Separate observations (short, bounded, untrusted), canonical assertions (durable, versioned), sessions (working state) and cold history (retained under limits). State machine: draft -> active or disputed; active -> superseded/archived/disputed; disputed -> active or superseded after evidence; archived -> active only via explicit restore/revalidation; purged is terminal. Pinned is independent of state; it prevents automatic destructive maintenance, not explicit authorized correction. Verification states: asserted, observed, tested, owner_confirmed, refuted. Confidence is heuristic, not calibrated probability. Read frequency does not verify truth.

## 2. Ingestion algorithm
Authenticate/authorize scope; validate size/type/encoding; redact or reject secrets before persistence (including audit/queue); normalize NFC/line endings and whitespace only where meaning preserved; calculate hash on canonical serialized fields; resolve identity by explicit key, then exact scoped alias/hash. Same identity and content => evidence/access update with idempotency, no revision growth. Same identity and compatible verified change => CAS revision (expected revision required), preserve previous historical state. Different value => mark disputed unless evidence explicitly demonstrates supersession and applicable branch/commit. Ambiguous semantic match => candidate queue, never auto-merge solely on embedding score. New identity => create draft/active according to evidence policy. All writes atomically update revisions, graph, FTS and audit; queue embedding separately. Return created/unchanged/updated/conflict/rejected with IDs/revisions.

## 3. Compaction types
Structural (automatic): duplicate normalized assertions, duplicate edges, stale checkpoints, coalesced access events. Semantic (proposed by agent or explicit optional local model): combine repeated summaries; keep atomic facts with separate keys/evidence; create overview node referencing facts rather than collapsing unrelated entities. Temporal: supersede outdated facts with new verified revisions; preserve branch applicability. Graph: redirect truly equivalent node IDs, rewire edges preserving relation, qualifier and evidence; dedup exact typed edges; avoid self-loops unless relation explicitly permits; keep redirect for old references. Storage: expire eligible archive, incremental cleanup; SQLite page reclamation is separate from semantic compaction.

## 4. Plan/apply protocol
A plan contains ID, scope, operation kind, exact input node/revision/edge IDs and versions, expected hash, proposed output, evidence mapping, affected neighbors, pinned/conflict flags, estimated byte/node changes, expires_at (initial 24h). Plan creation read-only except plan record. Validate proposal schema, no new unsupported facts, no loss of atomic assertions/edge provenance, no unauthorized scope, no pinned destruction, no redirect cycle. Exact duplicate structural merges may auto-apply; ambiguous/semantic/pinned/conflicting cases require owner or configured authorized maintenance approval. Agent summaries are untrusted proposals, not verified facts. Apply under one short transaction with CAS on all inputs; stale returns STALE_PLAN, replan. Store undo journal of changed states and refs, update FTS/embeddings invalidation, commit operation ID; retry idempotently. Rollback creates compensating transaction and revisions; if later changes touch inputs, require new review. Hard purge cannot be undone except from surviving backups.

Pseudocode:
```text
plan = discover_candidates(scope, budget)
validate_scope_and_evidence(plan)
if policy_allows(plan):
  transaction:
    compare_input_versions(plan)
    preserve_atomic_facts_and_evidence()
    rewire_and_dedup_edges()
    update_current_revisions_and_fts()
    record_redirects_and_audit()
    enqueue_embedding_refresh_after_commit()
else:
  queue_for_review(plan)
```

## 5. Session compact update
On start: resolve project, get bounded context and latest relevant handover tied to branch/commit. During work: checkpoint only material changes, not every tool call. Checkpoint fields: goal, completed[], pending[], blockers[], decisions[], affected_paths[], validation{command,result,commit}, start_commit/end_commit, next_action, unresolved_conflicts. Bound 4 KiB summary and 20 items per list (configurable). At close: update same session summary, extract durable facts with evidence, expire redundant checkpoints. If agent crashes, last checkpoint is marked incomplete; never say work completed without validation. A new session can resume pending work and check Git diff. Do not assume access to all provider transcripts or hooks; explicit MCP calls mandatory fallback.

## 6. Importance and retention
Tier working (session), hot (frequently useful active), durable (stable verified facts), cold (superseded/archived). Ranking score: base_importance * 2^(-days_since_meaningful_use/half_life), bounded to [0,1]; proposed half-life 60 days for transient observations, 180 for durable noncritical facts. Reinforce only confirmed useful events or explicit owner pin, coalesce repeated hits; no truth upgrade from reads. Pinned constraints and current verified architecture/security requirements do not decay into deletion. Low score -> archive candidate, not delete. A candidate must have no required active references, be outside retention hold and not pinned. Orphan cleanup requires explicit relation policy; isolated node can still be valuable.

## 7. Initial configurable budgets
| Item | Default proposal |
|---|---|
| Active nodes per project | 10,000 soft; 20,000 hard |
| Total active nodes | 100,000 soft; 120,000 hard |
| Max node content | 16 KiB UTF-8 |
| Active database + WAL | 512 MiB soft; 1 GiB hard target |
| Total local data (excluding explicit model packs) | 2 GiB soft; 3 GiB hard target |
| Raw observations | disabled by default; if opted in 7 days / 50 MiB cap |
| Checkpoints | latest 3 per session; 30 days after closure |
| Superseded revisions | keep latest 5 + pinned/evidence-required, 90-day expiry eligibility |
| Cold archive | 180 days eligibility; 512 MiB soft cap |
| Audit metadata | 90 days / 100 MiB, preserve necessary provenance |
| Backups | last 3 valid + weekly up to 4, total 1 GiB budget |
| Logs | 5 rotated x 5 MiB |
| Pending jobs | 1000 hard; coalesce by job key |

These are starting limits, not measurements. Byte budgets account for DB/WAL/archive/backups/logs; do not promise instant physical file shrinkage. Reserve space for WAL/transaction/backup (initial 256 MiB free minimum plus estimated operation cost); preflight writes, reject new nonessential ingestion at hard limit, allow safe deletion/export/repair. Never silently delete protected data to satisfy caps. If pinned/required records exceed limit, enter quota-blocked state and surface owner action. Purge expired unprotected history only if retention policy permits; backup copies expire independently and may retain purged data until expiry. No unlimited archive or log growth. SQLite incremental auto_vacuum set at DB creation if chosen; checkpoint bounded, full VACUUM explicit/idle with disk headroom.

## 8. Scheduler
Per write: exact dedup/upsert, quota check. Every 100 changed records or 15 min with pending work: incremental structural compaction. Session close: compact handover. Daily: evaluate decay and eligible archive. Weekly: integrity/backup retention/FTS optimization, eligible prune. Idle AC power: optional semantic candidate generation and embeddings; on battery or high CPU defer heavy jobs. OS idle/power detection adapter is optional, fail conservative. Job leases, bounded retries (3, exponential backoff with jitter), stale lease recovery, dead-letter status, cancellation and manual rerun; no busy loop. Use single maintenance worker and time slices. Never start local LLM automatically unless opted in; no external API calls from engine.

## 9. Required tests
Exact duplicate 1000 retries yields one current assertion; change produces revision not new identity; conflicts preserve both claims; parallel writes CAS; pinned node survives pressure; merge preserves evidence and edge meaning; stale plan rejects; injected failure at each apply step rolls back; rollback after independent change; redirect cycles rejected; quotas and low disk fail safely; cold search explicit; session crash partial state; expired records actually reclaim logical space; maintenance restart resumes leases. Test semantic false positives and contradictory near-duplicates; measure quality, not just reduction rate.

## 10. Master lifecycle extension
Protected active seed/curated skills are exempt from decay, experience compaction and automatic prune. Master uses version-based update, review, explicit activation, rollback and revoke; only superseded eligible revisions and expired staging are retention candidates. Retain initial previous two approved versions subject to protected references and quota. Master 128 MiB soft / 256 MiB hard, staged 100 MiB cap included in overall local budget. Owner can disable/revoke; no auto-import/download. Project-specific exception remains project experience; cannot rewrite master. See SKILL_ENGINE.md.
