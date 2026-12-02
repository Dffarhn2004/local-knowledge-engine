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

| 023 | Owner dashboard chat through locally installed agent CLIs (Claude Code, Codex) using the owner's subscription | Date 2026-12-01, approved by the owner in session. Amends 012 and NFR-03: the engine itself still has no network client, but on an explicit chat request it starts a CLI that sends the message and a bounded single-scope excerpt to Anthropic or OpenAI. Per-request consent, separate consent for personal memory, audit entry without content, one process at a time, 180 s and 512 KiB limits, empty working folder, API-key variables removed so no metered billing. The agent gets no MCP credential and no tools: Claude runs with `--tools ""` in safe mode; Codex runs read-only with execution features disabled and any reported tool activity discards the answer. Codex isolation depends on its feature flags and sandbox, so re-probe after Codex updates. Proposals are validated against the sent records and applied only through confirmed owner endpoints. Alternatives rejected: pattern-only chat, local model, metered API keys, giving the agent MCP tools. Personal use on the owner's machine only. No schema migration; remove `src/chat` and its two routes to revert. |

| 024 | Persist owner chat history (migration 19) | Date 2026-12-02, owner requested. `chat_threads` and `chat_messages` per scope: 50 chats, 200 messages each, 8000 characters per message; full limits refuse, nothing is pruned automatically. Proposals are not stored. Secret-like text is replaced before storage. Owner delete is permanent; scope purge and backups include chats; portable graph export does not. History sent to the agent is now read from the store. Upgrade needs `lke init`; older binaries cannot open schema 19, so copy the data folder first. |
| 025 | Owner connects agents from the dashboard | Date 2026-12-02, owner requested. An authenticated owner session with CSRF can register a project folder, issue one agent credential for a Personal or project scope (never Master), and grant or remove read-only Master skill access. The credential is returned once with `Cache-Control: no-store`, kept only in the page until closed or left, and never written to client configuration, which names an environment variable. At most 100 active agents from this path; names are checked. Consequence accepted by the owner: anyone holding a live dashboard session can now mint credentials, which previously needed a local terminal. No schema migration. |
