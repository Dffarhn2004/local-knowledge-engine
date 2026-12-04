# Obsidian-inspired knowledge workspace

Status: implementation in progress on `codex/obsidian-workspace`, 2026-12-04. Draft notes, links/backlinks, note graph, Markdown export/import, optional vault polling, bundled math/media/note-embed preview extensions and a Windows desktop window are coded but unverified. Direct note publishing, Obsidian community plugin compatibility and a native WebView2 host remain open. LKE remains a local Rust application with scoped SQLite storage, an embedded loopback dashboard, and MCP access for coding agents.

## What “like Obsidian” means here

The owner should be able to write, find, connect, and revisit knowledge in a familiar three-pane workspace. A note is readable on its own; links and backlinks make its context discoverable; the graph helps navigate actual relationships. LKE adds evidence, revision history, review state, and scoped retrieval for agents. “Like Obsidian” does not imply a pixel copy, plugin compatibility, or automatic reading of every file on the machine.

Obsidian stores Markdown notes in a local vault and supports internal links, backlinks, and global/local graph views. These references inform interaction design, not a claim of file-format compatibility:
- https://obsidian.md/help/data-storage
- https://obsidian.md/help/links
- https://obsidian.md/help/plugins/backlinks
- https://obsidian.md/help/plugins/graph

## Present baseline and gaps

The `main` branch has a scoped memory list, owner-created typed memory, search, a bounded graph, and a node inspector with evidence/revisions/relations. Owner-created memory is immediately active and owner-confirmed. It is a durable assertion, not a private scratch note. The feature branch adds separate draft notes, safe Markdown preview, scoped links/backlinks, bounded note graph, explicit export/import, and optional continuous vault polling. These changes are unverified and not shipped. Direct note publication remains unimplemented.

| Surface | Current | Next experience |
|---|---|---|
| Left | Scope selector, destination navigation, memory search | Scope/project tree, note list, tags or saved filters, quick open |
| Center | Memory list or graph, selected detail | Markdown note editor/preview and linked memory details; graph as a switchable view |
| Right | Node inspector | Backlinks, outgoing links, related memories, evidence, revisions, review state |
| Graph | Scoped, paged stored memory nodes/edges | Click-through global graph plus focused local graph, both bounded and filterable |

On a narrow screen the panes become tabs/stacked views. Preserve keyboard access and a textual list alternative to the graph.

## Domain model and trust boundary

1. Add owner-authored `Note` records within Personal or one registered Project scope: stable ID, title, Markdown body, tags, revision, timestamps, and draft/published/archived state. A note is a human workspace item, separate from the existing typed, evidence-backed memory node. Master Brain skills are not ordinary notes.
2. A draft note is absent from agent search/context by default. Publishing a note for agent retrieval is an explicit action with a preview showing the exact content and scope; alternatively the owner can promote a selected claim into the existing typed memory workflow. Do not silently turn freeform text into a verified fact. Published notes must be labeled as owner-authored notes, not evidence-backed assertions.
3. Parse explicit internal links on save. Store link references by stable target ID, not only title. `[[Title]]` invokes suggestions in the current scope; ambiguous titles require selection. Renaming preserves the link target. Unresolved text stays visibly unresolved and does not create or activate a target automatically.
4. Support note-to-note and note-to-memory links in the same scope. Do not let a project note link into another project's data. A Personal-to-Project link is excluded initially; show an explicit unresolved/out-of-scope indication instead of leaking a title. Typed memory relations retain their existing meaning and evidence; editorial links do not become causal/evidence edges.
5. Backlinks are derived from saved explicit links. Optional “unlinked mentions” are suggestions only, never auto-created links or facts. A local graph opens around the current item at bounded depth; a global graph stays within the selected scope with server-side limits and paging.
6. Render Markdown safely as inert content: no script/HTML execution, no automatic remote fetches, and no direct route from note content to agent instructions. Reuse existing input, size, scope, CSRF, audit, retention, backup, and secret-handling constraints. Agent-written notes, if added later, begin as untrusted drafts with provenance.

## Interaction walk-through

1. Choose Personal or a project in the left rail; the list, search, graph, and contextual pane clear on scope change.
2. Create a draft note, write Markdown, and insert `[[API Auth]]` via a scoped suggestion. Save revisions with optimistic concurrency; a stale editor offers a compare/reload path and never overwrites newer content.
3. Open `API Auth`; see outgoing links, backlinks, and a local graph around it. Click a neighbor to open its note or memory detail. Filter the graph by item type, status, and relation; indicate that only a bounded subset is loaded.
4. Review a claim and explicitly promote it into a typed memory with source/evidence and owner confirmation, or explicitly publish the note as note content for agents. Keep provenance and revision links to the original note.
5. Export selected scoped notes as Markdown and open the folder in Obsidian. Imports first show a dry-run of added, changed, ambiguous, and rejected entries; apply only after owner review and backup.

## Markdown interoperability phases

- Phase 1: one-way Markdown export of scoped notes with stable IDs in frontmatter and relative links when possible. Exclude credentials, private session content, Master Brain internals, and unpublished drafts unless explicitly selected. Escape unsafe filenames and check path traversal.
- Phase 2: explicit import of a selected folder, bounded files/bytes, frontmatter and link resolution, collision report, dry-run, backup, transactional apply, and a clear trust label. Imported notes start as drafts. Do not ingest arbitrary folders in the background.
- Phase 3: optional explicit attachment of a new empty local folder to one scope. While serving, poll bounded Markdown files every five seconds. Keep baseline hashes and revisions, sync one-sided changes, show concurrent edits/deletions as conflicts or missing files, and let the owner decide with fresh hash/revision guards. No implicit deletion or agent path selection. The portable graph JSON remains the lossless format for typed nodes/revisions/evidence; Markdown and SQLite both require backup.

## Delivery slices and acceptance

### W1 — Notes and editor
Add a scoped note schema/storage/API and owner UI to create, edit, archive, search, and open draft notes. Preserve revision CAS, audit, byte limits, and scope clearing. Acceptance: a note survives restart, draft is omitted from agent context, stale save refuses without loss, another project cannot retrieve it.

### W2 — Links and contextual pane
Add scoped `[[...]]` suggestions, stable link IDs, unresolved-link indications, outgoing links and backlinks, rename-safe navigation, and note-to-memory links. Acceptance: a renamed target still opens; backlinks update after link removal; same-title ambiguity and cross-scope references do not silently resolve.

### W3 — Graph navigation and publishing
Expose bounded local graph and extend the existing graph view to include notes and editorial links with distinct legend/filter. Add explicit publish/promote workflows with provenance. Acceptance: clicking graph/list opens the correct item; a draft never appears in agent retrieval; publishing cannot cross scope; the graph shows a load bound and a text alternative.

### W4 — Markdown portability
Add scoped export, then reviewed dry-run import. Acceptance: an exported fixture opens as readable Markdown with working relative links in Obsidian; rejected paths/collisions cannot write; imported notes remain drafts; restore from pre-import backup is documented and exercised before release.

## Implementation order and scope control

Reuse the embedded UI and existing scope selector. W2 and W3 may share graph APIs, but keep link parsing, link storage, and graph rendering independently reviewable. The feature branch implements W1 draft notes, W2 basic links, W3 note graph, W4 export/import and optional folder sync. The preview covers common Markdown, GFM tables/tasks, callouts, footnotes, KaTeX equations, bounded owner-only local media and same-scope note transclusion (two nested levels, six fetches per preview). Trusted bundled preview extensions are toggleable; Obsidian community plugins are not compatible or executed in LKE. Direct note publication and native WebView2 packaging remain open. Validation has been deferred by the owner; mark unchecked acceptance items NOT RUN until tested.
