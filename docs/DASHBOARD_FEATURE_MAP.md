# Dashboard feature-to-screen map

Source: `assets/dashboard/` fragments, stylesheet, and ordered feature scripts assembled and served by `src/http/dashboard.rs`, redesigned per [DASHBOARD_REDESIGN_BRIEF.md](DASHBOARD_REDESIGN_BRIEF.md). This is a source audit. Check the dated verification entry below for the exact static and Rust checks; full visual browser QA remains outstanding.

Persistent shell: scope selector (Personal memory plus a "Projects" group), Personal/Project badge, theme switch, Refresh all, and seven destinations. Owner session starts automatically on the loopback UI. Routes are URL fragments (`#/reviews/conflicts`), so refresh and back/forward keep the destination.

| Capability | Screen (route) | Handler | API |
|---|---|---|---|
| Owner session bootstrap | Shell | startup | `GET /session`; expiring HttpOnly cookie and CSRF token |
| Project list and scope selection | Shell | `loadProjects` | `GET /projects` |
| Store metrics | Overview `#/overview` | `loadStats` | `GET /stats` |
| Next-step links and queue counts | Overview, navigation | `renderPending` | derived from the list calls below |
| Graph pages, filter, load more, zoom | Knowledge `#/knowledge` | `graph`, `draw` | `GET /graph` |
| Node content, evidence, revision history | Knowledge inspector | `detail` | `GET /nodes/{id}` |
| Pin, unpin, confirm draft | Knowledge inspector | `detail` actions | `POST/DELETE /nodes/{id}/pin`, `POST /nodes/{id}/review` |
| Conflict keep/accept | Reviews `#/reviews/conflicts` | `loadConflicts`, `resolveConflict` | `/conflicts` |
| Compaction approve, reject, undo | Reviews `#/reviews/compactions` | `loadCompactions` | `/compactions` |
| Semantic decisions | Reviews `#/reviews/semantic` | `loadSemanticReviews` | `/maintenance/semantic-reviews` |
| Similarity candidates, open review | Reviews `#/reviews/similarity` | `loadSimilarityCandidates` | `/maintenance/similarity-candidates` |
| Exact-duplicate merge and undo | Reviews `#/reviews/merges` | `loadMerges`, `loadMergeUndos` | `/maintenance/merges`, `/maintenance/merge-undos` |
| Starter-pack approval, pack and skill inventory, search, paging | Skills `#/skills/library` | `loadSkills`, `activateStarter` | `/skills`, `/skills/activate` |
| Manifest validate, stage, correct | Skills `#/skills/imports` | `validateSkillImport`, `stageSkillImport`, `updateStagedImport` | `/skills/imports`, `/preview`, `/{id}/manifest` |
| Inspect, diff, license review, reject, activate, rollback, revoke | Skills `#/skills/imports` | `importCard` | `/skills/imports/{id}/...` |
| Outcome feedback and project exceptions | Skills `#/skills/project` | `loadSkillEvaluation`, `addSkillException` | `/skills/evaluation`, `/skills/exceptions` |
| Jobs queue, run, cancel, resource override and probe | Maintenance `#/maintenance/jobs` | `loadMaintenanceJobs`, `createMaintenanceJob`, `probeResources` | `/maintenance/jobs` |
| Embedding model status, activate, deactivate | Maintenance `#/maintenance/model` | `loadModels` | `/models` |
| Retention preview and apply | Maintenance `#/maintenance/retention` | `previewRetention`, `applyRetention` | `/maintenance/retention` |
| Scope purge preview and apply | Maintenance `#/maintenance/purge` | `previewScopePurge`, `applyScopePurge` | `/maintenance/purge` |
| Audit activity | Maintenance `#/maintenance/audit` | `loadAudit` | `GET /audit` |

All routes are under `/api/v1`.

## Behavior changes

API routes, request bodies, list limits, and confirmation prompts are unchanged. These interaction changes were made:

- Changing scope clears the node inspector, graph, scoped queues, exception inputs, purge preview, and status message. Late responses for a previous scope are discarded. Signing out or losing the session clears rendered data.
- Record actions send the scope under which the record was loaded.
- A failed load shows an error with Retry and no longer stops the remaining panels from loading.
- Buttons ignore repeat clicks while their request is running.
- Cancelled typed-phrase prompts and some previously silent successes now show a status message.
- The inspector shows node kind and each revision's verification, date, and evidence, all already returned by the node API.

## Backend capabilities not represented

- `GET /api/v1/maintenance/jobs/limits` has no UI (also true before the redesign).
- `GET /api/v1/audit` accepts `scope_id`; the dashboard still lists all scopes.
- MB-08 mentions routing selection explanations; the dashboard router has no endpoint for them.

## Second UI pass (2026-12-01)

Owner-approved changes: Indonesian UI copy (screen names above are the routes; labels are now Ringkasan, Pengetahuan, Tinjauan, Skill, Perawatan), left sidebar above 900px, metrics first on the overview with the scope card replaced by one sentence, long explanations folded under "Pelajari" with data-changing warnings kept visible, translated state labels (logic still compares raw values), and a bounded deterministic force layout for the graph with labels hidden above 60 nodes. Server error messages, skill content, node types, and confirmation phrases are shown as returned.

## Verification state

Checked 2026-12-01 in the Claude desktop built-in browser against a throwaway loopback mock server with synthetic data (not the Rust binary): JavaScript syntax (`node --check`); overview, knowledge, conflicts, skill library, and purge screens at 1366x768 in dark scheme; node inspector; overview and knowledge at 375x812 in light scheme without horizontal scroll; 200-node graph in light scheme (one redraw about 49 ms); no console errors seen.

NOT verified: action flows and confirmations, remaining tabs, login, error states, keyboard and screen-reader behavior, color contrast, CSP behavior, and anything against the real binary and a synthetic isolated database. The binary embeds this file at compile time, so it must be rebuilt first.

## Third UI pass: shadcn-like styling (2026-12-01)

Plain CSS modeled on shadcn/ui (zinc tokens); no dependency or build step added. Inline SVG navigation icons. Native `confirm`/`prompt` replaced by one in-page `<dialog>`: Cancel is focused by default (the phrase input when typing is required); Escape, Cancel, route change, and sign-out all cancel. Typed phrases are still compared exactly before any request. Supersedes "confirmation prompts are unchanged" above: messages are translated and now shown in this dialog.

Checked on the synthetic mock server: dialog cancel by Escape, button, and route change sent no write request; starter activation sent the expected body after confirmation; a wrong purge phrase sent nothing and the exact phrase sent the expected body with Enter. Visual check of overview, skills, conflicts, purge, and knowledge (dark and light, one mobile screen); no console errors seen. Other confirmation call sites were not exercised.

## Owner feature gaps (2026-12-01) — NOT COMPILED

| Capability | Screen | API (under `/api/v1`) |
|---|---|---|
| Search all memories in a scope, filter by state, paged (25) | Pengetahuan, Daftar memori | `GET /memories` |
| Relations (first 20) and content of the 5 latest revisions | Node inspector | `GET /nodes/{id}` |
| Correct, archive, restore as draft | Node inspector | `POST /nodes/{id}/correct`, `/archive`, `/restore` |
| List agents and revoke access | Akses agent (sixth destination) | `GET /agents`, `POST /agents/{id}/revoke` |
| Create and list backups; quota usage | Perawatan, Backup & kuota | `GET`/`POST /backups`, `GET /memory-stats` |
| Skill routing explanation | Skill, project tab | `POST /skills/route-preview` |

Rules: every write needs the owner session and CSRF; Master is refused; correction and archive are revision-guarded; archive deletes nothing and is refused while pinned, disputed, or under a pending review; agent writes and generic review cannot revive an archived memory; the agent list never returns credentials or hashes; at most 100 backup files can accumulate through this button. Restore of a backup and agent creation stay in the CLI. Editable budgets are not implemented (limits are constants).

Evidence: `rustfmt --check` and `node --check` only, plus UI flows against a synthetic mock server. The Rust code and its new tests have NOT been compiled or run.

Update: the owner features were later compiled and verified; the "NOT COMPILED" note above is superseded by the 2026-12-01 verification entry in PROGRESS.md.

## Chat and theme (2026-12-01)

Agent & chat screen: `GET /api/v1/chat/providers`, `POST /api/v1/chat`. Proposal cards: theme, navigate, backup, memory rewrite (used for compaction, saved as an owner-confirmed revision), archive, project skill exception, skill draft into the import form (source and license left empty). Chat history stays in page memory and clears on scope change or sign-out. Theme (system, light, dark) is a sidebar button or the local phrases "mode gelap" / "mode terang", stored in `localStorage`. A skill limited to a single project is not supported.

## Chat and Agent split (2026-12-01)

Supersedes the combined screen above. `#/chat`: up to 20 in-memory conversations per page, each bound to its scope, with its own consent. `#/agents`: provider login status (`GET /api/v1/chat/providers`), browser sign-in started by the CLI (`POST /api/v1/chat/providers/{provider}/login`, one at a time, 5 minute limit), and MCP credentials. Account email and organization are not returned.

Update 2026-12-02: chats are saved (ADR-024), superseding the in-memory note above. `GET /api/v1/chat/threads`, `GET`/`DELETE /api/v1/chat/threads/{id}`.

## Modular refresh (2026-12-03)

The page is assembled from seven view fragments under assets/dashboard/views/, document/shell wrappers, style.css, and seven ordered classic scripts under assets/dashboard/js/ (shared dashboard state remains in the core script environment). The Rust router embeds these files, serves same-origin CSS/JS routes, and removes inline-script permission from CSP. Styling uses shared semantic light/dark tokens and distinct navigation, page headings, metric groups, task cards, forms, and responsive layouts. Empty external-skill source metadata gets an inline accessible explanation before a request; external source and license claims must be verified and are never invented. API behavior and write confirmations remain unchanged.

Windows evidence: cargo fmt --all -- --check, Clippy with -D warnings, and cargo test --workspace --locked (60 passed) succeeded; release build succeeded in target/codex-dashboard. HTTP smoke returned 200 for /, /health, the stylesheet, and all seven scripts, and confirmed all seven view sections and same-origin script CSP. Ordered scripts compiled together without binding collisions. The screenshot's audit-memori draft reproduced 400 request is invalid; its generated source URL, upstream revision, and license fields are empty, which violates the manifest contract. Browser visual review after the server update, mobile viewport, keyboard/focus, contrast, and assistive-technology checks remain NOT RUN.
