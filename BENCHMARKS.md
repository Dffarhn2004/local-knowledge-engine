# Performance and quality gates

All numbers below are proposed acceptance targets, NOT measured results. Report actual numbers and failure reasons; do not mark pass without evidence. Reference machine: Windows 11 x64, Intel i9-class laptop, 16 GB RAM, optional RTX 4060 8 GB. Record exact CPU, memory, OS, power mode, disk, Rust/SQLite versions, commit, build flags, model and background workload. CPU-only core; GPU not required.

## 1. Core targets
| Scenario | Initial target |
|---|---|
| Idle core working set / private bytes | <=30 MiB working set preferred; <=50 MiB private bytes; report both |
| Idle process CPU | <0.5% normalized total machine CPU over 60s |
| Startup ready | p95 <1s excluding install/migration/model |
| FTS exact/keyword 100k nodes | p95 <50ms warm, p99 <150ms |
| Bounded graph neighborhood 100k nodes/500k edges | p95 <50ms warm |
| MCP end-to-end local retrieval | p95 <150ms without provider/model |
| Upsert including durable SQLite commit | p95 <100ms at 4 concurrent clients |
| Mixed concurrent load | 4 clients, 20 ops/s total for 10min; no data loss, <1% retryable errors |
| Dashboard graph 200 nodes/400 edges | usable interaction; p95 expansion API <150ms |
| Compaction | 100-record batch p95 <250ms excluding model; maintenance yields |
| Soak | 8h mixed idle/load; no unbounded growth, no corruption, no unrecovered deadlock |
| Backup/restore | 100% fixture integrity, expected counts and sampled hashes |
| Hard limits | no unbounded queue, graph expansion or response; quota failure explicit |
| Optional embedding | measure cold load, resident memory, CPU/GPU, p95; initial target <=500 MiB incremental RAM for selected small model; no required pass for core |

Targets may conflict with durable fsync, Windows antivirus, DB size and runtime; tune only after measurements, never weaken security/durability just to pass. Cold search and tail latency reported separately. Core additional external API cost zero; agent provider usage not zero.

## 2. Fixtures
Deterministic seeded generator: 1k, 10k, 100k active nodes; 5 edges/node avg, skewed degree hub, 3 scopes + global, 20% duplicate observations, 5% conflict candidates, revisions, archives, pinned nodes, evidence references; synthetic secrets canary only. Include sparse, dense, cycles and cross-scope attempts. Generate fixture files locally, never commit databases. Reference dataset contains known correct retrieval answers and false semantic near-duplicates.

## 3. Measurement method
Release build locked, same machine, warm-up 20 operations, >=1000 operations per latency case, 5 repetitions; report median of runs plus per-run p50/p95/p99, throughput, error types, DB/WAL/archive sizes. Cold run restart process; distinguish OS cache not cleared. Windows process private bytes/working set and CPU via documented counters, sample at 1s; idle dashboard closed and embedding disabled. Use criterion or equivalent Rust harness; PowerShell script captures metrics and metadata. Measure peak RAM and steady state under load/maintenance, not just idle. Compare graph only, FTS only and hybrid on same labeled queries; recall@k, precision@k, MRR, stale/incorrect fact rate, context bytes/estimated tokens, latency. For compaction measure active count/bytes, total retained bytes, facts preserved, false merge rate, evidence integrity and actual reclaimed storage. No quality claim from node reduction alone.

## 4. Test matrix
Unit: normalization, identity, scoring, traversal, decay, validation. Integration: SQLite migrations, CAS, FTS, scope, rollback, backups, quotas, MCP tool contracts. Property/fuzz: arbitrary graph edits, malformed JSON, redirect cycles, merge idempotency. Concurrency: simultaneous updates, busy writer, crash recovery, job leases. Security matrix in SECURITY.md. End-to-end: real client smoke tests and handoff fixture, dashboard real storage, offline core startup. Regression fixture for each bug. Fault injection: disk full, readonly DB, interrupted restore, cancelled maintenance, corrupted backup, unavailable model.

## 5. Report template
docs/results/<commit>/report.md: date, hardware, commands, fixture seed/count, versions, raw artifact paths (sanitized), expected vs actual, pass/fail/not-run, rationale, corrective actions. Keep small aggregate reports in Git only; never raw real data or tokens. If Windows test not available, mark blocked and do not claim support. All P0 correctness/security tests required; performance target misses recorded and release labeled preview until accepted by owner.

## 6. Master Brain gates (v0.2)
Validate exact 305 catalog unique keys / 15 starter keys; seed twice idempotent, offline init; registry FTS and graph invariants; import dry-run no active mutation; approval hash, CAS rollback/revoke; script payload never executes. Labeled 60 tasks A-J, 1000 active synthetic skills: proposed route p95 <=75ms, precision@3 >=0.75, 0 known incompatible/revoked/unauthorized selections, 100% serialized byte cap. Compare no-skill vs selected-skill downstream validation, relevance, stale rate, latency, total bytes and RAM. Include adversarial tasks, dependency cycles, unknown stack, malformed imports, scope tampering. All targets unmeasured. Do not conflate 305 metadata with active skill count.
