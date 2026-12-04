# Project Inbox, work items and agent context

Status: implemented on `codex/project-workflow` as code; Rust, database migration, browser and real MCP client checks NOT RUN.

## Owner flow

1. Select a registered project and open **Pengetahuan → Inbox & pekerjaan**. `Ctrl+Alt+I` focuses the capture form while the app window is active. Capture title, short text and optional source reference; this remains private owner data.
2. Explicitly turn an Inbox entry into a **decision** or **task**. The original entry is retained as processed provenance. A decision can create a linked task with its own title, body and status. Tasks use `todo`, `doing` and `done`; decisions stay `active`. Editing uses revision compare-and-swap, with a side-by-side conflict view and an explicit merge choice.
3. Select 1–8 work items or notes that are already published to this project, enter a pack name, then review the exact project, item revisions and content. A second write with the preview hash commits the same snapshot under an immediate transaction. Until then the agent cannot retrieve Inbox entries or new work items through this feature.
4. A project-granted agent sees the active pack in `get_project_context.context_pack` subject to the same serialized byte budget, or can call `get_active_context_pack`. Each item carries its kind, revision, status, source reference and unverified trust label. Revocation removes future reads. Note unpublication/archival or note republication at a different revision invalidates the pack, requiring owner review and republication.

## Bounds and separation

- Project scope only. Inbox holds at most 200 pending entries per project; the work item table holds at most 2,000 entries per project. The dashboard loads the 100 most recently updated work items and 50 published note choices. Capture body and work item body are at most 8 KiB each.
- One active pack per project; at most eight selected items and 16 KiB serialized content. All writes use the existing loopback owner session, CSRF and quota controls. Stored text is displayed inertly; no URL is fetched or executed from a source reference.
- The pack is a snapshot. Edits to decisions/tasks do not update it automatically. The owner previews and republishes to update the snapshot. Unpublishing a note referenced by a pack hides the entire pack from subsequent MCP reads; an agent that already read it or a previous backup can still contain the prior text.
- These decisions and tasks are owner-curated workflow records, **not** evidence-backed typed memory. The existing memory promotion and `upsert_memory` review lifecycle remain separate.

## Deferred verification

- Compile and run migrations v20–v23 on a disposable store and on a restored older backup, then verify quota and scope purge rollback/backup.
- Test private Inbox isolation, two simultaneous owner edits, stale preview rejection, note withdrawal, MCP grant revocation and bounded context trimming on an actual binary.
- Check keyboard and narrow-screen UI on Windows, then run the repository quality gates and real Cursor/Codex/Claude MCP client matrix.
