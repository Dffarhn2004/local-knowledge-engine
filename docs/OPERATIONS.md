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

The same `lke serve` process also serves the local dashboard at `http://127.0.0.1:7890/`. Sign in with the owner token printed once by `lke init`. The browser receives a 30-minute in-memory HttpOnly cookie and a CSRF token; the session is lost when the process stops. The dashboard provides project statistics, paged graph data, evidence and revision history, draft confirmation, memory pin/unpin, conflict resolution, and compaction proposal review. Compaction applies a same-node candidate as a new revision while preserving all input evidence; the previous current revision remains available through the bounded operation list and can be undone only while no later edit or conflict has changed the node. Pinned or disputed nodes cannot be compacted. It does not edit MCP client configuration or expose the database path.


## Retention maintenance

The dashboard's Retention maintenance panel only targets personal or project scopes. Preview uses an age threshold of 30–3650 days (default 365) and keeps at least 1–50 superseded revisions per node (default 5). It selects at most 200 candidates per batch, and reports revision text bytes as an estimate; shared evidence can reduce the actual bytes reclaimed. Current revisions, pinned nodes, open-conflict nodes, and revisions referenced by feedback, conflicts, or compaction history are excluded. Master is never eligible.

Apply requires an unexpired owner-authenticated preview and its hash. The engine recomputes the exact candidate set and aborts if it changed, creates and validates a SQLite backup first, then deletes only the listed superseded revisions and evidence that has no remaining references. This is a permanent cleanup operation; retain the generated backup filename shown in the dashboard if rollback may be needed. There is no background retention scheduler.
