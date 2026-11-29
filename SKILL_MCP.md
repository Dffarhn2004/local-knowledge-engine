# Master Brain MCP and operator API

Extends MCP_SPEC.md; existing transport, auth, idempotency, bounds, error and project rules apply. Skills are data/guidance, not dynamically registered executable MCP tools. Master read grant is separate from Personal/Project access; each skill tool requires both the caller's project read grant and explicit Master read grant. Public health exposes no registry details.

Current implementation exposes active-only list/search/get/route/feedback for the owner-approved bundled starter pack. The dashboard supports full-pack inventory and hash-bound owner activation. Resource reads, context-envelope integration, external imports, revision lifecycle, disable/rollback, and skill graph views remain unimplemented.

| Tool | Inputs | Output |
|---|---|---|
| list_skills | project_id, domain?, status=active, limit?, cursor? | metadata with stable_key, revision, source, state; planned separately when requested |
| search_skills | project_id, query, stack?, limit?, cursor? | matching active metadata; deterministic rank is returned by route_skills |
| get_skill | project_id, stable_key, revision_id?, sections?, max_bytes? | bounded active text sections, source/license state/version; inactive revisions are unavailable; oversized responses return a bounded error |
| get_skill_resource | project_id, revision_id, resource_id, max_bytes? | bounded approved text resource with provenance; no arbitrary path or executable |
| route_skills | project_id, task, stack?, task_type?, max_skills?, max_bytes? | selected approved guidance, dependency/conflict reasons, omitted, budget |
| record_skill_feedback | project_id, stable_key, revision, useful, evidence_ref?, reason?, idempotency_key | idempotent project-scoped feedback; no truth/approval mutation |

get_project_context may accept include_skills=false by default for backwards compatibility, task summary, stack and skill_budget; if true combine project memory and routed skills under shared cap. Response planes explicitly separated, master skill read cannot imply global personal grant. Agent cannot use arbitrary skill content to call other tools. Owner-only dashboard/CLI for lifecycle operations.

Example (planned response, synthetic):
```json
{"schema_version":1,"selected":[{"key":"workflow.systematic-debugging","revision":"1.0.0","origin":"original","reason":"task_type=debug; active compatible skill","steps":["Reproduce with a small fixture","Collect evidence and test one hypothesis"],"source_ref":"seeds/core-v1.json","execution":"text_only"}],"deferred":[],"conflicts":[],"truncated":false,"estimated_tokens":115}
```
Never present example as real tool output. Validate actual JSON schemas in implementation; application errors add SKILL_NOT_ACTIVE, SKILL_INCOMPATIBLE, SKILL_DEPENDENCY_MISSING, SKILL_REVOKED, LICENSE_REVIEW_REQUIRED, IMPORT_INVALID, IMPORT_QUARANTINED, OWNER_APPROVAL_REQUIRED, BUDGET_EXCEEDED. No full external text in errors.

CLI (planned): lke skill catalog/list/show/search; lke skill seed --dry-run; lke skill import --source PATH --revision SHA --dry-run; lke skill review <plan>; lke skill approve <plan> (owner confirmation); lke skill activate <pack>; lke skill disable <key>; lke skill rollback <key> <revision>; lke skill revoke <revision>; lke skill export --format agent-skills --dry-run. No credentials on command line; mutating commands use owner session/OS access and explicit confirmation, never auto fetch. Use source manifest for URL review, not blind install commands.

Dashboard currently exposes /api/v1/skills inventory and a CSRF-protected hash-bound starter activation route. Revision history, skill graph, imports, route inspection, usage analytics and disable/rollback remain future work. Read metadata initially, paginate, graph 200 nodes max. Display planned vs active, review required vs approved, license, pinned revision, source, applicability, dependency, reason, trust, last evaluation. Mark disabled/revoked, never show fake counts or execute upstream scripts.
