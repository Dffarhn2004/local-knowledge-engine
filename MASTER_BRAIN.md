# Master Brain — normative extension v0.2
This specification extends v0.1. Where it conflicts with an earlier statement, this document and SKILL_ENGINE.md govern seed skills; all project isolation, data integrity and owner approval rules remain in force. Master Brain is curated knowledge, not model training or a claim that agents think identically.

## 1. Product objective
A clean installation must not start with an empty useful knowledge base. LKE provides a versioned protected local knowledge pack for engineering skills, while experience accumulates independently. A task can access task-specific skills and project facts in a single bounded handoff. Do not inject the whole catalog into a prompt, load every SKILL.md at startup, install arbitrary tools, or perform inference merely because a skill exists.

## 2. Knowledge planes
| Plane | Purpose | Mutability |
|---|---|---|
| Master | Curated generic skills, patterns, constraints, checklists, anti-patterns | Immutable revisions; owner-approved activation/update |
| Personal | Owner preferences, reusable conventions and exclusions | Owner-controlled; no automatic global promotion |
| Project | Current architecture, requirements, code facts, decisions | Scoped verified revisions, conflicts and pinning |
| Experience | Session outcomes, bugs, failures, solutions and lessons | Scoped evolving memory, retention policy |
Master has dedicated logical namespace separate from global personal and project scopes; it is NOT a writeable global scope. No direct project-to-master graph FK/edge in MVP. Use a typed association table keyed by project scope + skill revision for recommendation/use/exception, authorized by project grant; Master is never mutated by the association. Internal master edges only connect master entities. Existing global scope becomes Personal; project experience is classified within project scope. Global experience promotion remains owner-approved. Retrieval unions allowed read planes only, with explicit plane labels, provenance and separate ranking.

## 3. Trust and authority
Priority: owner policy and current task > repository instructions and verified current code/constraints > applicable reviewed skill guidance > suggestions/observations. This is applicability, not an excuse to override security controls. Skills are untrusted external content until reviewed. Agent cannot grant itself permission, approve its own external skill, bypass project instructions or transform a skill into system-level authority. Treat owner-approved skill as advisory bounded task guidance, not executable policy. Protected means lifecycle will not auto-prune active baseline, not infallible. Owner can disable, replace, revoke or remove it. Project exceptions are scoped and evidence-backed; cannot change Master.

## 4. First-start experience and distribution
Repository contains an original 15-skill starter pack (seeds/core-v1.json) and 305-topic target catalog (seeds/catalog.json). The starter is text-only and local-authored; content is a draft requiring review/test before first release. Catalog entries are metadata/planned topics, not installed skills. On first init, load embedded immutable manifest, validate schema, content hash and relationships, insert transactionally and idempotently, expose review status and catalog counts. Owner explicitly accepts bundled pack once before activation; no per-skill manual installation required for reviewed bundled baseline. Fresh install can remain offline after building; third-party packs optional and not required for core. Phase 0 builds/validates pack format; Phase 1 activates persisted starter; Phase 2 routes via MCP. No mandatory Python/Node/local LLM. No live download during init/serve.

## 5. Functional requirements (extension)
| ID | Priority | Acceptance |
|---|---|---|
| MB-01 | P0 | Fresh init seeds original starter with stable IDs; second init no duplicates; offline; counts match manifest |
| MB-02 | P0 | Registry records source, trust, revisions, license review and lifecycle; distinguish planned, installed, approved, active |
| MB-03 | P0 | Graph includes typed skill relationships and source provenance; no project/master write mixing |
| MB-04 | P0 | Task routing selects reviewed compatible skills with deterministic ranking, rationale and byte budget |
| MB-05 | P0 | Progressive disclosure: metadata -> relevant sections -> explicitly requested resources; no full catalog context |
| MB-06 | P0 | Text-only import dry-run validates format, limits, license, hash and paths; script execution disabled |
| MB-07 | P0 | Update preview/diff/approve/activate/rollback atomic; no silent upstream updates; old active remains until success |
| MB-08 | P0 | Dashboard catalog, skill detail, relations, trust/status, source, selection explanations and owner review |
| MB-09 | P0 | Agent sees same versioned skill context via MCP; cannot self-approve, mutate master or grant execution |
| MB-10 | P1 | Skill outcome feedback tracks applicability and usefulness, not truth; scoped exceptions and evaluation |
| MB-11 | P1 | Native Agent Skills import/export compatibility and explicit client opt-in bridges; no auto edits |
| MB-12 | P1 | Optional semantic route, offline data lookup and additional audited packs; fallback to keyword |
| MB-13 | P0 | Master retention quota and bounded staged imports; protected pack preserved; revoked skill absent from default retrieval |
| MB-14 | P0 | Security tests for prompt injection, malicious archive, unauthorized approval, dependency cycles and scope leaks |

## 6. Graph and UI
Skill graph types: Skill, Pattern, Principle, AntiPattern, Checklist, Technology, Source, Pack, Capability, Domain, VersionConstraint. Relationships: requires, related_to, alternative_to, conflicts_with, implements, prevents, applies_to, belongs_to, derived_from, supersedes. requires is directed acyclic; related may cycle; conflicts symmetric; supersedes acyclic. No fictitious fact edges; related candidates may remain unresolved until corresponding skill imported. Edges have provenance/status/weight, weight is a heuristic. Graph UI separates master clusters and project graph, shows relationship overlay via authorized association only. Filter by domain, installed/active status, source, version and trust; view source/licensing, triggers, steps, anti-patterns, checklist, dependencies, examples, version diff, usage and scoped exceptions. Disable or rollback from owner UI; no one-click execution of downloaded code.

## 7. Catalog goals
A-J 305 target topics, 15 authored starter entries. Counts are curated coverage targets, not 305 upstream SKILL.md files, downloads or endorsements. Prefer smaller high-quality activation. Sources in seeds/sources.json are candidates and reviewed for existence at landing-page level where marked; exact revision, file paths, licenses, security and compatibility must be verified before import. Do not invent source paths. Official documentation can inform original summaries with citations and licensing compliance. A missing upstream is not a blocker for core; mark unavailable and use original reviewed baseline.
