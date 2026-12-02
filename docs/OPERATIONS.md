# Local backup and restore operations

These commands never replace the active database.

## Create a verified backup

`lke backup` writes a timestamped SQLite backup under the configured data directory's `backups` folder. An explicit destination is accepted only when its parent directory already exists and the destination does not.

The generated file is checked with SQLite integrity and foreign-key checks and must match the binary's schema migration checksum.

## Preview a restore

`lke restore <backup-file> [scratch-destination]` validates the source database, copies it into the configured data directory's `scratch` folder, then validates the copy again. Relative destinations are resolved inside `scratch`. Absolute destinations are accepted only when they resolve inside `scratch`. Existing files and paths that escape scratch are rejected.

Inspect the restored copy with `lke doctor` after selecting it through a separate test data directory. The command intentionally does not swap, rename, or overwrite the live database.

## Start the authenticated MCP service

Run `lke serve` after `lke init`. The server binds only to `127.0.0.1:7890/mcp`. It requires a bearer credential issued with `lke agent add <scope-uuid> <name>`; enter the credential through the MCP client's supported secure header mechanism. Do not place it in a project file, URL, shell argument or log. Use `lke agent verify <scope-uuid> [--write]` with the credential on stdin to check a grant, and `lke agent revoke <agent-uuid>` to revoke it.

The MCP endpoint accepts only Host `127.0.0.1:7890`; an Origin, when present, must be `http://127.0.0.1:7890`. Requests are limited to 1 MiB and 120 requests per agent per minute. The server exposes scoped project memory tools; Master search requires a separate explicit read grant. Client version/config compatibility still needs a smoke test on the actual installed Cursor, Codex and Claude Code versions.

The same `lke serve` process also serves the local dashboard at `http://127.0.0.1:7890/`. Opening it creates a temporary browser session automatically; no owner token or sign-in step is required. The browser receives a 30-minute in-memory HttpOnly cookie and a CSRF token; the session is lost when the process stops. Dashboard access trusts the current local OS user, so other programs running as that same user are within the trust boundary. The dashboard provides project statistics, paged graph data, evidence and revision history, draft confirmation, memory pin/unpin, conflict resolution, compaction proposal review, exact-duplicate graph merge, Master skill inventory/import lifecycle controls, redacted audit activity, and an owner-only scope purge preview/apply flow. Compaction applies a same-node candidate as a new revision while preserving all input evidence; the previous current revision remains available through the bounded operation list and can be undone only while no later edit or conflict has changed the node. Pinned or disputed nodes cannot be compacted. It does not edit MCP client configuration or expose the database path.

## Exact-duplicate graph merge

The **Exact duplicate merge** panel is owner-only and applies only to Personal or Project scopes; Master is excluded. A candidate must have the same node type, title, content hash, active state, and verification class, and must have no open conflict, pending compaction, or existing redirect. The dashboard binds its preview to the current nodes, revisions, incident edges and evidence, revision evidence, and pins. Apply requires the exact phrase `MERGE <source-id> INTO <target-id>`, rechecks the hash in a write transaction, and creates and validates a full-database backup first.

The merge carries revision and edge evidence to the surviving target, rewires and deduplicates typed edges while retaining their evidence, transfers a source pin, archives the source revision, and records a same-scope redirect so old node IDs resolve to the target. A redirect is bounded to 16 hops and cycle-checked. There is no live undo action for graph merges; the verified pre-merge backup is the recovery point. Keep it until the merge has been inspected. This is exact identity matching only; it does not infer semantic equivalence.


## Project skill exceptions and evaluation

The **Project skill evaluation & exceptions** panel only works for a registered project scope. It groups existing agent skill feedback by exact skill version and fixed task category, and shows useful/not-useful counts; new feedback requires an evidence reference and category. Those counts are applicability evidence, not truth or approval. An owner can record an exception for an active reviewed skill version with a source reference that already exists in that project's memory and a reason. Exceptions are scoped to that project and exact version, audited, and applied to skill routing; they never change or disable the Master skill. Retraction is audited and allows that version to route again in the project. Personal scope and Master inventory are not affected.

## Retention maintenance

The dashboard's Retention maintenance panel only targets personal or project scopes. Preview uses an age threshold of 30–3650 days (default 365) and keeps at least 1–50 superseded revisions per node (default 5). It selects at most 200 candidates per batch, and reports revision text bytes as an estimate; shared evidence can reduce the actual bytes reclaimed. Current revisions, pinned nodes, open-conflict nodes, and revisions referenced by feedback, conflicts, or compaction history are excluded. Master is never eligible.

Apply requires an unexpired owner-authenticated preview and its hash. The engine recomputes the exact candidate set and aborts if it changed, creates and validates a SQLite backup first, then deletes only the listed superseded revisions and evidence that has no remaining references. This is a permanent cleanup operation; retain the generated backup filename shown in the dashboard if rollback may be needed. There is no background retention scheduler.


## Scope purge

The **Delete scope data** panel supports Personal memory and registered project scopes. Preview binds the complete scoped record set to a hash and reports counts; it refuses the protected Master plane. Apply requires the exact phrase `PURGE SCOPE <scope-id>`, rechecks the hash inside a write transaction, creates and validates a full-database backup, then removes scoped facts, evidence, edges, feedback, conflicts, sessions, handovers, maintenance plans, and scoped audit entries. Project registration and agent grants remain. A compact audit event records the purge under Master.

The preview is bounded to 100,000 records and 64 MiB of serialized data; larger scopes fail closed. The backup contains the pre-purge database, including the records just removed. The dashboard discloses its path; delete that backup separately when its retention period ends. A stale preview must be regenerated before retrying.

## Agent Skills export

Use `lke skill list` to print active skills and their stable keys. After an owner has activated and approved a skill, export it to a new directory under the destination parent:

```powershell
lke skill export "<active-skill-key>" .\\agent-skills
```

Use the exact stable key from the Master skill inventory. The command creates a new output folder and does not overwrite an existing skill folder. `lke skill export-all <output-parent>` applies the same rule to the complete active owner-approved inventory, with a 500-skill and 25 MiB cap. On Unix, it sets the folder to mode 0700 and each file to 0600. It writes `SKILL.md` and hash-validated text resources only. It does not export or run scripts. Imported skills retain their reviewed license identifier; LKE does not assign a license to original skills whose license state is undecided.

Local Agent Skills directories can be prepared for quarantine with `lke skill manifest <directory> <pack-id> <version> <source-url> <revision> <license> <new-output-json> [license-text-sha256]`. The command reads only `SKILL.md` and supported text files under `resources/`, `references/`, or `assets/`, validates bounds and provenance fields, and writes a new JSON manifest without staging it. Review the upstream revision and license, then submit the manifest through the dashboard's **External skill quarantine** panel. It does not fetch, activate, or execute the skill.

After `lke init`, run `lke skill preview <manifest-json>` to validate an existing manifest and check current import quota without staging it. Submit the inspected JSON through the dashboard quarantine panel.

## Master Brain starter skills

A fresh database stores the 15 original text-only starter candidates as inactive and keeps the 305 catalog topics as planned metadata. The dashboard lists the exact pack version and manifest hash. An owner may accept and activate the full bundled starter pack from the Master Brain panel; activation is a single transaction and validates the manifest, local-authored/text-only origin, dependency references, and acyclic requirements. `init` never activates skills.

Agents need both a read grant for their Personal/Project scope and an explicit read grant for `master` before list/search/get/route tools can return active skills. Routing is deterministic, caps output at 8 KiB by default, and returns advisory text only. Skill metadata reports the repository license as undecided; do not redistribute the pack as a licensed artifact. Skill feedback is scoped to the project and cannot approve, activate, or change the truth state of a skill. Owner-only external imports accept bounded Markdown manifests and never fetch, unpack, or execute them. License review, activation, rollback, and exact-version revocation are separate owner actions.
