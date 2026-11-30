# Master Brain MCP and operator API

Extends MCP_SPEC.md; existing transport, auth, idempotency, bounds, error and project rules apply. Skills are data/guidance, not dynamically registered executable MCP tools. Master read grant is separate from Personal/Project access; each skill tool requires both the caller's project read grant and explicit Master read grant. Public health exposes no registry details.

Current implementation exposes active-only list/search/get/route/feedback for active reviewed skills. Feedback requires an evidence reference and one fixed category: implement, review, debug, design, test, plan, or unknown; it does not store task text. Project-scoped owner exceptions are stored against an exact skill revision and exclude that version from routing only in the selected project; the owner dashboard also shows bounded per-project useful/not-useful aggregates. Feedback does not change Master truth or approval. The dashboard supports full-pack inventory and hash-bound owner activation. Resource reads, context-envelope integration, revision lifecycle, and full skill graph views remain unimplemented.

| Tool | Inputs | Output |
|---|---|---|
| list_skills | project_id, domain?, status=active, limit?, cursor? | metadata with stable_key, revision, source, state; planned separately when requested |
| search_skills | project_id, query, stack?, limit?, cursor? | matching active metadata; deterministic rank is returned by route_skills |
| get_skill | project_id, stable_key, revision_id?, sections?, max_bytes? | bounded active text sections, source/license state/version; inactive revisions are unavailable; oversized responses return a bounded error |
| get_skill_resource | project_id, revision_id, resource_id, max_bytes? | bounded approved text resource with provenance; no arbitrary path or executable |
| route_skills | project_id, task, stack?, task_type?, max_skills?, max_bytes? | selected approved guidance, dependency/conflict reasons, omitted, budget |
| record_skill_feedback | project_id, stable_key, revision, task_type, useful, evidence_ref, reason?, idempotency_key | idempotent project-scoped feedback grouped by a fixed task category; both category and evidence are required; no raw task text or truth/approval mutation |

`get_project_context` accepts `include_skills=false` by default for backwards compatibility. When true, it requires both the project read grant and an explicit Master read grant, then returns project memories and the advisory `skill_route` under one serialized byte cap. If the cap is tight, route details and selected skills are trimmed and marked truncated; project and Master planes remain explicit. Task summary, stack filters, and a skill-specific budget are not implemented yet. Agent cannot use arbitrary skill content to call other tools. Owner-only dashboard routes now support read-only import preview, staged quarantine, corrections while quarantined, source/license review, explicit activation, and rollback; archive/resource import, external resource reads, and native skill export remain open.

Example (planned response, synthetic):
```json
{"schema_version":1,"selected":[{"key":"workflow.systematic-debugging","revision":"1.0.0","origin":"original","reason":"task_type=debug; active compatible skill","steps":["Reproduce with a small fixture","Collect evidence and test one hypothesis"],"source_ref":"seeds/core-v1.json","execution":"text_only"}],"deferred":[],"conflicts":[],"truncated":false,"estimated_tokens":115}
```
Never present example as real tool output. Validate actual JSON schemas in implementation; application errors add SKILL_NOT_ACTIVE, SKILL_INCOMPATIBLE, SKILL_DEPENDENCY_MISSING, SKILL_REVOKED, LICENSE_REVIEW_REQUIRED, IMPORT_INVALID, IMPORT_QUARANTINED, OWNER_APPROVAL_REQUIRED, BUDGET_EXCEEDED. No full external text in errors.

CLI (planned): lke skill catalog/list/show/search; lke skill seed --dry-run; lke skill import --source PATH --revision SHA --dry-run; lke skill review <plan>; lke skill approve <plan> (owner confirmation); lke skill activate <pack>; lke skill disable <key>; lke skill rollback <key> <revision>; lke skill revoke <revision>; lke skill export --format agent-skills --dry-run. No credentials on command line; mutating commands use owner session/OS access and explicit confirmation, never auto fetch. Use source manifest for URL review, not blind install commands.

Dashboard currently exposes /api/v1/skills inventory and a CSRF-protected hash-bound starter activation route. Revision history, skill graph, imports, route inspection, usage analytics and disable/rollback remain future work. Read metadata initially, paginate, graph 200 nodes max. Display planned vs active, review required vs approved, license, pinned revision, source, applicability, dependency, reason, trust, last evaluation. Mark disabled/revoked, never show fake counts or execute upstream scripts.
