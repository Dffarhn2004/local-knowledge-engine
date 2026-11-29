# Architecture specification

## 1. Runtime
One foreground/native Windows user process, lke.exe, binds IPv4 127.0.0.1 only by default. Axum HTTP router + official Rust MCP SDK (rmcp candidate); Tokio bounded async orchestration. SQLite via rusqlite with bundled SQLite, FTS5 capability checked at startup, WAL, foreign_keys=ON on every connection, busy_timeout configured (initial 3s), synchronous=FULL for durable writes unless documented owner choice. Use a dedicated writer thread/actor with bounded queue, short explicit transactions; readers on bounded blocking workers with independent read connections. No synchronous SQLite I/O on async runtime. Start with two read workers and one writer, tune empirically. Do not write a new SQL engine.

```mermaid
flowchart TD
  A[Cursor / Codex / Claude Code] --> B[Scoped MCP gateway]
  D[Local browser] --> C[Authenticated dashboard API]
  B --> E[Application services]
  C --> E
  E --> F[Graph / lifecycle / retrieval]
  F --> G[Bounded SQLite writer and readers]
  G --> H[(Local SQLite WAL)]
  E --> I[Optional lazy embedding worker]
  J[Maintenance scheduler] --> E
```

## 2. Repository layout and boundaries
Start as one Cargo package with modules; split into workspace crates only after clear dependency boundaries justify it. Earlier multi-crate idea is a future option, not required for MVP.
```text
Cargo.toml
Cargo.lock
src/
  main.rs          # CLI / composition root
  config.rs        # validated settings
  domain/          # types, invariants, errors
  storage/         # SQLite migrations, repositories, transaction actor
  graph/           # traversal, typed edges, redirects
  retrieval/       # FTS, scoring, budgets, optional embedding
  lifecycle/       # dedup, revisions, compaction, retention
  sessions/        # checkpoints and handovers
  mcp/             # transport and tool adapters
  http/            # dashboard routes, auth, static assets
  maintenance/     # bounded jobs, backup, health
  security/        # scope, input validation, redaction
assets/            # embedded browser assets, no CDN
migrations/
tests/             # integration, fixtures, failure injection
benches/
scripts/
docs/
```
Dependency direction: transport -> app service -> domain/storage traits; domain never imports transport. Storage is responsible for transactional invariants, not UI. Share the same authorization and mutation path across MCP, CLI and dashboard; no bypass routes. Use Rust enums for node/edge/status types; serialize stable snake_case; avoid unnecessary generics and framework layers.

## 3. Technology and dependency policy
Rust stable (MSRV recorded after lock), Cargo.lock committed. Candidates: tokio, axum, rmcp, rusqlite, serde, serde_json, tracing, clap, uuid, blake3/sha2, time, secrecy, constant-time token verification via vetted crate, rust-embed or include_bytes. Validate API compatibility against actual pinned releases, build Windows first, audit licenses and dependency tree. No invented APIs. Prefer static/bundled SQLite and embedded assets. Cytoscape.js or lightweight canvas graph library may be vendored with license; JS is presentation only. No npm runtime at installation; asset build tooling only if needed. FastEmbed/ONNX optional feature, no mandatory model startup; native dependencies/model files may require separate distribution. Core single exe does not imply embedding add-on has zero files.

## 4. Storage paths
Default %LOCALAPPDATA%/LKE/:
- data/knowledge.sqlite3 (+ WAL/SHM managed by SQLite)
- config/settings.toml (non-secret settings)
- auth/ (OS-restricted credential store or DPAPI-protected secrets where appropriate)
- backups/ (bounded consistent snapshots)
- models/ (optional, explicit model install)
- logs/ (structured metadata only, bounded)
- run/ (instance lock, no secret in PID file)
Use Windows per-user ACL, no shared temp directory for sensitive data. Allow --data-dir explicitly for tests/portable use; canonicalize, reject unsafe paths. Never store data inside source repo by default.

## 5. CLI contract (planned)
lke init [--data-dir PATH]; serve [--port 7890]; status; stop; doctor; project register/list; agent add/revoke; backup create/list/restore; maintenance plan/run; export/import; config validate; version. Destructive restore/purge requires explicit confirmation, no hidden --force default. Exit 0 success; 2 invalid args/config; 3 unavailable; 4 conflict/lock; 5 storage/quota; 6 authorization. Tokens displayed only on explicit issuance; never log or place in command arguments by default. Graceful shutdown: stop accepting writes, drain within deadline, rollback incomplete transactions, checkpoint if safe; OS crash recovery relies on SQLite.

## 6. Dashboard API
GET /health returns minimal readiness no paths/data; authenticated /api/v1/projects, /graph?project_id&root&depth&limit, /nodes/{id}, /nodes/{id}/revisions, /conflicts, /maintenance, /stats. Mutation endpoints for scoped correction, pin, compaction preview/commit, backup and purge require auth + CSRF/origin policy and explicit confirmation where irreversible. JSON envelopes {data,request_id,next_cursor?} or {error:{code,message,retryable},request_id}. Use bounded pagination and opaque signed/validated cursor. Default limit 50 max 200. No external JS/fonts. Escape untrusted text; no raw HTML rendering from memory. Dashboard owner authentication separate from agent scopes.

## 7. Resource control
Bound request body 256 KiB, maximum node content 16 KiB UTF-8, batch 32 observations, max 8 concurrent tool requests, writer queue 128, traversal depth 2 default max 4, visited 1000 max; timeout default 5s for reads and 10s writes, cancel safely. Large maintenance scheduled in small transactions (initial 100 records or 250ms work per slice), yields to interactive requests. Use backpressure (retryable BUSY), never unbounded queues or background tasks. Embedding jobs queued with bounded length, deduplicated by revision+model, one worker, pause/unload when inactive.

## 8. Reliability
Schema migration ledger with version/checksum, pre-migration backup, transactional DDL where supported. Refuse incompatible/newer database. Never copy live DB file without WAL consistency; use SQLite backup API or equivalent verified snapshot. Restore to temporary separate directory, integrity/foreign_key checks, owner confirmation, stop writer then atomic replace with recovery copy. Startup quick_check configurable; deep integrity_check on maintenance/restore. No auto-recreate corrupted store. Log operation IDs, counts and latency, not text. Use clock injectable in lifecycle tests; UTC timestamps, monotonic duration measurements.

## 9. Deployment and operations
Initial supported Windows 11 x64 foreground executable. Owner can opt into Task Scheduler at user logon later; do not install service/admin or alter client configs automatically. No Docker, WSL or separate database required at runtime. Build tools may require Rust toolchain and Windows MSVC build tools. Release archive contains exe, checksums, notices and instructions; model pack separately optional. Verify offline startup after dependency build. Uninstall removes binary/startup entry only; data deletion is a separate explicit operation. Linux/macOS future compatibility is best effort, not release guarantee.

## 10. v0.2 master registry extension
Add src/skills/{registry,seed,import,route,compile,review,update} modules when needed; reuse the same writer, SQLite, FTS, auth and job budgets. Embed reviewed seed manifest via include_str!/include_bytes!, no separate runtime. Master tables are described in SKILL_ENGINE.md; do not duplicate project storage. No outbound traffic at init/serve. Optional native export is explicitly owner-authorized. Master skill graph is separate with scoped project usage links, not cross-scope edges.
