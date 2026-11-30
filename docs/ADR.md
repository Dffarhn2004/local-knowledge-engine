# Initial architectural decision records

Status: proposed baseline accepted for specification, implementation verification pending. Owner can revise. New ADRs append with date, status, alternatives, consequence and migration.

| ADR | Decision | Rationale / tradeoff |
|---|---|---|
| 001 | Rust native core, Windows first | Predictable resource usage and memory safety; compile/dependency complexity accepted. Not C++/Zig custom unsafe core or Go GC. |
| 002 | Modular monolith, one package initially | Simpler AI maintenance and packaging; split crates only with evidence. |
| 003 | SQLite WAL + FTS5, graph tables | Embedded durable DB, no server; graph traversal bounded in Rust; Neo4j not required. |
| 004 | Official MCP SDK, HTTP loopback + optional stdio bridge | Cross-client interoperability without separate stores; real compatibility tests mandatory. |
| 005 | Embedded browser UI | Avoid Electron and second runtime; JS graph library presentation only, no external CDN. |
| 006 | Typed canonical nodes, revisions, sources, edges | Prevent append-only memory and preserve provenance; schema complexity managed by tests. |
| 007 | Deterministic compaction first | Low cost, safe exact dedup; semantic proposals reviewed, no inference service required. |
| 008 | Explicit project scopes and owner-only global promotion | Prevent client data mixing; no automatic broad cross-project transfer. |
| 009 | Optional local embeddings | Keyword/graph baseline first; model files/RAM optional and benchmarked. |
| 010 | Bounded retention and backup, quota-blocked safety | No infinite archive; protected data never auto-deleted; owner handles exhausted budget. |
| 011 | Specification-first automated gates | Minimize manual coding supervision but retain owner approval for security/destructive operations. |
| 012 | No required cloud/API/telemetry | Local storage; cloud agents may transmit retrieved context, disclosed explicitly. |
| 013 | No automatic transcript harvesting | Version-specific hooks opt-in; explicit MCP checkpoint fallback. |
| 014 | License decision remains open | Repository is public; do not imply that public access grants reuse rights or publish release artifacts until the owner decides licensing. |

| 015 | Protected Master Brain separate from Personal and scoped project experience | Prevent automatic experience edits to curated skills; explicit scoped association only. |
| 016 | 15 original starter candidates + 305 planned metadata topics | Offline initial baseline, no invented imported skills; quality over quantity. |
| 017 | Text-only import, pinned hash review and license gate | Supply-chain safety; no mandatory runtime or external script execution. |
| 018 | Deterministic skill router and progressive disclosure | Small context, optional embeddings later, no required model calls. |
| 019 | Owner-approved versioned master updates and bounded retention | Protect active baseline; revocation and rollback supported. |
| 020 | First offline embedding pack is local `hashed_ngram_v1` | Keeps core free of ONNX/native model deps and network downloads; owner installs a local pack (`model.json` + `weights.bin`) via CLI; hybrid search falls back to FTS when no model is active or loading fails. A future optional ONNX/FastEmbed feature may replace the encoder without changing registry/index contracts. |
| 021 | Modular `src/storage/` plus `http`/`mcp`/`retrieval` folders | One Cargo package remains; god-file `storage.rs` is split by concern with re-exports so callers keep `storage::`. Further crate splits wait for clearer dependency boundaries. |
| 022 | Defer FR-18 tray/startup and local inference summarizer for v1 usable release | Tray/startup: AGENTS.md forbids automatic startup without owner authorization; SECURITY prefers no elevated service; product is a loopback foreground process first. Local summarizer: optional paid/local model risk; FR-13 already covers offline embedding packs without auto-download; a summarizer would need separate owner opt-in, model lifecycle, and threat-model work. Revisit only with explicit owner authorization after P0/P1 verification. |
