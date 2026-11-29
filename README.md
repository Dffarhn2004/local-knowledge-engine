# Local Knowledge Engine (LKE)

A local-first, self-evolving knowledge graph and shared memory engine for heterogeneous AI coding agents, written in Rust. One native process, one embedded database, one canonical knowledge store for Cursor, Codex and Claude Code. No required cloud service, separate database, paid API, Node.js runtime or Docker.

**Status:** specification only; implementation and benchmark results do not yet exist. Windows 11 x64 is the first supported platform.

## Read before implementing

- [AGENTS.md](AGENTS.md): canonical agent instructions and quality gates.
- [PRD](PRD.md): requirements, scope and acceptance criteria.
- [Architecture](ARCHITECTURE.md): process, modules, storage and deployment.
- [Knowledge graph](KNOWLEDGE_GRAPH.md): graph model, schema and retrieval.
- [Memory lifecycle](MEMORY_LIFECYCLE.md): ingestion, compaction, versioning, retention.
- [MCP specification](MCP_SPEC.md): tools, sessions, client integration and error contracts.
- [Security](SECURITY.md): threat model and privacy controls.
- [Benchmarks](BENCHMARKS.md): reproducible measurement targets.
- [Roadmap](ROADMAP.md): phased implementation, verification and release.
- [Decision log](docs/ADR.md): initial architectural decisions.

## Intended workflow

1. Agent opens a repository and resolves its project scope.
2. Agent retrieves relevant, bounded context (not a full memory dump).
3. Agent performs the requested task and validates the result.
4. Agent records durable facts, evidence, decisions and a compact handover.
5. LKE consolidates duplicates, tracks conflicting or superseded facts and maintains storage budgets.
6. Another agent retrieves the latest valid knowledge and continues.

## Quickstart

```powershell
cargo build --release --locked
.\target\release\lke.exe init
.\target\release\lke.exe doctor
.\target\release\lke.exe serve
```

The local dashboard is served at http://127.0.0.1:7890/ and the MCP endpoint is http://127.0.0.1:7890/mcp (authenticated). The dashboard, storage and MCP server compile and pass automated Linux/Windows CI; actual Cursor, Codex, Claude Code, and browser compatibility still need smoke testing. The database belongs in the user's local application data directory, never in Git. The dashboard is served by the Rust binary with embedded assets.

The engine is local, but cloud-based coding agents may send retrieved context to their respective providers. No claim of offline inference, automatic capture of all chat histories, or identical reasoning across models is made.

## Development

Follow the phase gates in ROADMAP.md. Do not implement later phases until prerequisites pass. Use fixtures, not real client data. The first deliverable is a working, bounded, secure graph store and MCP integration, not a demo dashboard with fake data.

The repository is public and its license remains undecided. Public availability does not grant reuse permission. Do not publish release artifacts or claim third-party pack compatibility before the license, security, and release gates are complete.

## Master Brain extension (v0.2)
- [Master Brain](MASTER_BRAIN.md): protected initial skills and four knowledge planes.
- [Skill Engine](SKILL_ENGINE.md): import, versioning, routing, quotas, data model.
- [Skill MCP](SKILL_MCP.md): skill tool and owner API contracts.
- [Skill catalog A-J](SKILL_CATALOG.md): 305 planned topics and upstream candidates.
- [Seed manifests](seeds/README.md): 15 original text-only starter skills and machine-readable catalog.
- [Implementation handoff](docs/IMPLEMENTATION_HANDOFF.md): next-agent entry point.

The offline seed catalog and local memory engine are present. The dashboard can review and explicitly activate the 15 original starter skills; fresh init leaves them inactive. No external pack has been downloaded or approved, and client compatibility is unverified. See the v0.2 roadmap extension.
