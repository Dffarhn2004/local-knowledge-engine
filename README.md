# Kaitnalar

<img src="assets/dashboard/kaitnalar-logo.png" alt="Kaitnalar logo" width="560">

Kaitnalar (technical name: Local Knowledge Engine, `lke`) is a Rust application for local, scoped knowledge shared by coding agents. It stores project memory and a separate Master Brain registry in SQLite, then exposes authenticated MCP tools and an embedded owner dashboard on loopback. See the [brand guide](docs/BRAND.md) for the logo and product identity.

The [Obsidian-inspired knowledge workspace](docs/OBSIDIAN_WORKSPACE.md) includes scoped Markdown drafts, links/backlinks, note graphs, Markdown vault export/import, optional local vault synchronization, navigation, autosave/recovery, and explicit publication of revision-pinned note snapshots to scoped agents. The latest workflow remains unverified.

The project **Inbox & pekerjaan** view captures short meeting notes and ideas in a private Inbox. The owner can explicitly turn an entry into a decision or task, create a linked task from a decision, edit items with revision checks, then select up to eight work items or already-published notes for an agent context pack. The exact project scope and snapshot content appear in a preview before publishing; the Inbox itself is never exposed to agents. A scoped MCP reader can request the active pack, which is also included within the bounded project context response. Withdrawing a source note publication invalidates its pack. `Ctrl+Alt+I` focuses quick capture while the app window is active; a global system shortcut is not installed. The new schema requires `lke init` with a backup before opening an existing store on a new binary. These new flows are coded but not yet runtime verified.

## Status

This is active development, not a production release. Code added since the last verified Linux/Windows CI run, including the latest owner-dashboard features, has not passed the quality gates; see [docs/PROGRESS.md](docs/PROGRESS.md). Actual Cursor, Codex, Claude Code, and browser smoke tests for these new flows have not yet been recorded. Do not use it with important project data until the backup, security, and client-compatibility gates are complete.

## Implemented

- Offline initialization, seed validation, doctor checks, and versioned SQLite migrations.
- Personal and project scopes, registered worktrees, agent credentials and per-scope grants.
- Evidence-backed memory revisions, search, bounded graph traversal, sessions, checkpoints, and handovers.
- Authenticated loopback MCP and an embedded owner dashboard.
- The dashboard's built-in assistant uses Codex only. Claude Code, Cursor, and other compatible coding clients connect separately as scoped MCP clients.
- Conflict review, owner pins, scoped feedback, bounded compaction with CAS undo, owner-triggered retention, redacted audit activity, and hash-bound scope purge with a verified backup.
- Owner-triggered exact-duplicate graph merge for Personal/Project scopes, with a hash-bound preview, verified pre-merge backup, evidence/edge/pin transfer, and old-ID redirects.
- Versioned portable JSON graph export/import for Personal/Project scopes, with schema and content-hash validation, a dry-run, collision checks, a verified pre-import backup, and no executable payload.
- Project-scoped skill exceptions and outcome evaluation; owner exceptions suppress an exact active skill version only for that project.
- An original 15-skill starter pack that remains inactive until the owner explicitly reviews and activates its exact manifest.
- Deterministic, byte-bounded skill routing. Optional `get_project_context.include_skills` requires a separate Master read grant.
- Owner-only external skill import preview and quarantine. Imported Markdown is size/path checked, never fetched or executed, and requires separate license review, activation, version rollback, or exact-version revocation.
- Export of active owner-approved skills as Agent Skills-compatible `SKILL.md` directories, with hash-checked text resources and no executable files.
- Read-only batch Agent Skills folder preflight that reports all valid and invalid skill directories without writing manifests or printing skill contents.
- Best-effort batch conversion writes manifests for valid Agent Skills folders and records skipped folders in a report, so one malformed skill does not block the rest.
- Read-only routing evaluation reports retrieval metrics and route latency; `scripts/benchmark-routing.ps1` collects repeated Windows runs without copying task text.
- `lke capture checkpoint` submits an explicit bounded session summary with a scoped agent token from an environment variable; it does not read transcripts or install client hooks. See [docs/CAPTURE_ADAPTERS.md](docs/CAPTURE_ADAPTERS.md) for the hook contract.

## Build and start

Print the installed binary version with `lke --version`.

Use the locked Rust toolchain listed in `rust-toolchain.toml`.

```powershell
cargo run --locked -- validate-seeds
cargo run --locked -- init
cargo run --locked -- doctor
cargo run --locked -- serve
```

`lke init` prepares the local store without issuing an owner token. Open the dashboard at [http://127.0.0.1:7890/](http://127.0.0.1:7890/) while `lke serve` is running; it creates a browser session automatically on loopback. MCP coding agents still use separate scoped credentials.

Register a project before granting an agent access:

```powershell
cargo run --locked -- project register "C:\path\to\project" "My Project"
cargo run --locked -- project list
cargo run --locked -- agent add <project-scope-uuid> "codex"
```

The same steps are available in the dashboard under **Agent**. The agent credential is shown once. To let that agent read approved skills over MCP, the owner can add a read-only Master grant with `lke agent grant-master <agent-uuid>` (remove it with `revoke-master`). LKE does not edit client configuration automatically. Follow [docs/CLIENT_SETUP.md](docs/CLIENT_SETUP.md) for the Windows preview binary, local setup, and environment-based Cursor, Codex, or Claude Code configuration. See [MCP_SPEC.md](MCP_SPEC.md) for the transport contract and [docs/OPERATIONS.md](docs/OPERATIONS.md) for local operation.

## Portable graph transfer

Export a non-Master scope to a new JSON file. Import it into an existing Personal or Project scope only after reviewing the dry-run:

```powershell
cargo run --locked -- graph export personal .\personal.lke-graph.json
$targetScopeId = "paste-target-scope-id-from-project-list"
cargo run --locked -- graph import $targetScopeId .\personal.lke-graph.json --dry-run
cargo run --locked -- graph import $targetScopeId .\personal.lke-graph.json --apply
```

The importer validates the complete file and refuses canonical-key collisions; it never overwrites or merges existing nodes. Imported claims are marked observed, and current active memories become drafts for owner review. Applying creates a verified database backup first. See [docs/GRAPH_PORTABILITY.md](docs/GRAPH_PORTABILITY.md) for the format and limits.

## Markdown note workspace

### Desktop window on Windows

Run `powershell -NoProfile -File .\scripts\lke-desktop.ps1` from the repository. It starts the local LKE server when needed and opens **Catatan** in a separate Edge app window, without browser tabs or an address bar. After a release build, run `powershell -NoProfile -File .\scripts\lke-desktop.ps1 -InstallShortcut` once to create a Desktop shortcut. Use `-LkeExe C:\path\to\lke.exe` if the binary is outside the default release locations. Closing the app window stops only the server started by that launcher; an already running LKE server stays running. On first use with no database, the launcher runs `lke init`. An existing database is not migrated automatically; run `lke init` explicitly with a backup when upgrading schema. This is a standalone desktop window backed by Edge app mode, not yet a native WebView2 executable. See [desktop UX and release notes](docs/DESKTOP_WORKSPACE.md).

After building the current source and running `lke init` to apply the latest schema, open **Pengetahuan → Catatan** in the loopback dashboard or desktop window. Select Personal or one project, create a draft, type `[[` to find notes/memories, and use the right panel for backlinks and graph navigation. Draft notes are separate from verified agent memory. **Publikasikan ke agent** previews the exact saved revision and scope; its snapshot enters scoped MCP search/context as unverified owner-authored note data. Later edits stay private until explicitly republished; unpublish or archive removes access. **Jadikan memori agent** still opens the owner-memory form to create a separately confirmed assertion. The preview renders common Markdown, tables, tasks, folding callouts, footnotes, wikilinks, fenced code, and local KaTeX equations. Trusted bundled preview plugins for equations, local media, and bounded same-scope note embeds (`![[Title]]`) can be toggled in the note context pane. Raw HTML and remote media remain inactive.

Use `Ctrl+O` for scoped quick open and `Ctrl+K` for commands. Notes tagged `template` become selectable templates; `daily-template` is used for **Hari ini**. The editor replaces `{{title}}`, `{{date}}`, and `{{time}}` on insertion. A frontmatter helper adds top-level scalar `key: value` lines; **Saring properti** filters exact scalar values in the selected scope. Complex YAML remains untouched but is not indexed. Autosave follows a short idle delay. A separate bounded server-side recovery draft protects unsaved text without putting it in browser storage; stale edits show both versions for explicit manual merging. Recovery is best-effort if the process or machine stops before its request finishes.

Export up to 500 draft notes (8 MiB total) to a new folder under an existing directory:

```powershell
lke notes export personal .\exports
```

Open the resulting `LKE-vault-...` folder in Obsidian. Safe titles become filenames; names that are unsafe or collide get an ID suffix. Frontmatter carries the stable ID, human title as an alias, and tags. The explicit export never overwrites an existing folder.

For continuous sync, attach a separate **empty existing folder** through **Pengetahuan → Catatan → Vault Markdown lokal**. A `.obsidian` settings folder may already exist; copy Markdown notes into the attached folder after connecting. While `lke serve` runs, it scans every five seconds (up to 500 files, 8 MiB, four folder levels), writes new drafts to disk, imports new Markdown files as drafts, and exchanges one-sided edits. A renamed LKE-exported file retains its binding through `lke_id`. Simultaneous edits, deleted files and invalid notes need owner attention in the vault panel; no note or file is automatically deleted. Disconnecting keeps both copies. Neither side wins a conflict automatically. Back up the database and vault before upgrading to schema v23 because older binaries cannot open the upgraded store.

In a saved note attached to a vault, **Lampirkan media** stores a file in `attachments/` and inserts an Obsidian-style `![[attachments/filename]]` embed. Images, audio, video and PDF are served only to the authenticated owner, from the selected vault, with a 20 MiB read limit and an 8 MiB upload limit. The preview also recognizes `![caption](relative/path.png)`. SVG, HTML, remote URLs, arbitrary plugin bundles, and files outside the selected vault are not embedded. The PDF preview depends on the browser's built-in PDF support; a local PDF can still be opened directly from the vault.

To bring a folder of Markdown files back, preview first, inspect `conflicts` and copy the exact `expected_hash` from the preview. Apply creates a verified database backup and inserts new draft notes without overwriting existing titles:

```powershell
lke notes import personal .\exports\LKE-vault-... --dry-run
lke notes import personal .\exports\LKE-vault-... --apply <expected_hash>
```

The importer reads up to 500 UTF-8 `.md` files and 8 MiB, at most four folder levels. Symlinks and title collisions are refused. It recognizes LKE's own frontmatter; other Markdown frontmatter remains as note text. Imported links between matching filenames are rewritten to stable local IDs. This CLI operation remains separate from automatic sync.

## Agent Skills export

Export an active, owner-approved skill into a new Agent Skills directory:

```powershell
cargo run --locked -- skill list
cargo run --locked -- skill export "<active-skill-key>" .\agent-skills
```

The command creates one uniquely named skill folder under the output parent and refuses to overwrite it. It exports Markdown and validated text resources only; it never creates or runs scripts. The source license is included only when LKE has an explicit reviewed license identifier. See [docs/SKILL_IMPORT.md](docs/SKILL_IMPORT.md) for format limits.

To export every active, owner-approved skill in one pass, run `cargo run --locked -- skill export-all .\\agent-skills`. LKE preflights the full export set, caps it at 500 skills and 25 MiB, and refuses if any target folder already exists.

For a parent folder containing multiple skill directories, generate one manifest per skill in a single command:

```powershell
cargo run --locked -- skill manifests .\skills my-repo 1.0.0 "https://github.com/owner/repo/tree/<commit>/skills" "<commit>" MIT .\manifests
```

LKE validates all direct skill folders first, then writes up to 20 separate manifests into a new output directory. Preview the complete set without writing anything using `cargo run --locked -- skill preview-batch .\manifests\my-repo-1.0.0-manifests`, then stage each manifest separately through the dashboard. These commands never activate skills.

For importing a compatible local Agent Skills folder, create a bounded JSON manifest for the owner dashboard:

```powershell
lke skill manifest .\skills\my-skill my-skill-pack 1.0.0 "https://github.com/owner/repo/tree/<commit>/my-skill" "<commit>" MIT .\manifest.json
lke skill preview .\manifest.json
```

The manifest is not staged or activated automatically. Inspect its source revision and license, then use the dashboard quarantine flow. Compare an incoming manifest with the currently active version of the same external pack using `cargo run --locked -- skill diff .\manifest.json`; the command reports added, changed, unchanged, and removed skills/resources without writing to the database.
 The converter accepts a constrained frontmatter profile and text files under `resources/`, `references/`, or `assets/`; details and limits are in [docs/SKILL_IMPORT.md](docs/SKILL_IMPORT.md).

## Skill routing evaluation

Evaluate local routing against a labeled JSON fixture without saving task text or results:

```powershell
cargo run --locked -- skill evaluate .\routing-evaluation.json
```

The report includes precision@4, recall, exact match, active-label coverage, selected skills, and response sizes. See [docs/ROUTING_EVALUATION.md](docs/ROUTING_EVALUATION.md) for the fixture schema and metric definitions. This is a retrieval measure; it does not measure downstream task success.

## External skill import

Use the owner dashboard’s **External skill quarantine** panel. The manifest format and exact checks are documented in [docs/SKILL_IMPORT.md](docs/SKILL_IMPORT.md), with a synthetic example in [docs/examples/external-skill-pack-v1.json](docs/examples/external-skill-pack-v1.json). Validation is read-only. Staging only creates a bounded quarantine record; review and activation are separate owner actions.

The repository’s 305 catalog entries are planned topics, not installed or endorsed skills. The example pack is not seeded by `lke init`.

## Explicit session capture

A user-controlled hook or wrapper can call the opt-in `lke capture template|start|checkpoint|end|handover|handovers` commands to store bounded summaries and create or discover handovers. Credentials are read from an environment variable; LKE does not harvest transcripts or install client hooks. See [docs/CAPTURE_ADAPTERS.md](docs/CAPTURE_ADAPTERS.md) for command examples and summary limits.

## Continuation and status

- [docs/NEXT_STEPS.md](docs/NEXT_STEPS.md): ordered next coding work.
- [docs/REMAINING_REQUIREMENTS.md](docs/REMAINING_REQUIREMENTS.md): PRD requirements still open or unverified.
- [docs/IMPLEMENTATION_QUEUE.md](docs/IMPLEMENTATION_QUEUE.md): concrete implementation tasks for FR-13 through FR-16.
- [docs/VALIDATION_MATRIX.md](docs/VALIDATION_MATRIX.md): checks deferred until final verification.
- [docs/CODE_MAP.md](docs/CODE_MAP.md): source and document map.
- [docs/CONTINUATION_PROMPT.md](docs/CONTINUATION_PROMPT.md): ready-to-use next-session handoff.
- [docs/IMPLEMENTATION_HANDOFF.md](docs/IMPLEMENTATION_HANDOFF.md): current branch snapshot and read order.

## Project documents

- [AGENTS.md](AGENTS.md): repository instructions and engineering gates.
- [PRD.md](PRD.md): functional requirements and acceptance criteria.
- [ARCHITECTURE.md](ARCHITECTURE.md): runtime, storage, security boundaries, and limits.
- [MASTER_BRAIN.md](MASTER_BRAIN.md): knowledge planes and Master Brain requirements.
- [SKILL_ENGINE.md](SKILL_ENGINE.md): skill registry, routing, lifecycle, and import contract.
- [MCP_SPEC.md](MCP_SPEC.md): MCP tools and client setup.
- [docs/CLIENT_SETUP.md](docs/CLIENT_SETUP.md): Windows preview binary and MCP client quick start.
- [docs/DASHBOARD_REDESIGN_BRIEF.md](docs/DASHBOARD_REDESIGN_BRIEF.md): complete dashboard UX handoff and acceptance checklist.
- [docs/GRAPH_PORTABILITY.md](docs/GRAPH_PORTABILITY.md): scoped graph export/import format, validation, and limits.
- [SECURITY.md](SECURITY.md): threat model and defensive controls.
- [ROADMAP.md](ROADMAP.md): implementation phases and release gates.
- [docs/PROGRESS.md](docs/PROGRESS.md): implemented slices, CI evidence, and remaining work.
