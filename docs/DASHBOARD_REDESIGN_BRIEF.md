# Dashboard Redesign Brief

## Purpose

Use this brief to guide a complete owner-dashboard UX and visual redesign. The current page exposes many powerful features, but presents them as one long sequence of panels. The supplied screenshot shows the Master Brain skill inventory with provenance, license state, triggers, relationships, instructions, and warnings all visible at once. This makes the dashboard hard to scan and hides the basic task flow.

The redesign should make the next useful action easy to find while preserving every existing capability and its safety behavior. Treat this as a frontend information-architecture and interaction redesign. Do not redesign product requirements to simplify the UI.

## Current feature inventory

The next agent should map each item below to a discoverable screen before changing markup. Existing behavior must remain reachable.

### Overview

Project count, active/draft/disputed/pinned memories, pending compaction count, edge count, database size, current scope selection, refresh, and sign out.

### Knowledge

Bounded project graph pages, node filter, load-more, zoom, node detail, current content, evidence, revision history, pin/unpin, and draft confirmation.

### Reviews

Conflict keep/accept, similarity candidates, semantic decisions (keep both, contradiction, authored merge), exact-duplicate merge, hash-guarded merge undo, and same-node compaction approve/reject/undo.

### Master Brain skills

Original starter-pack review and activation, paged/searchable pack and skill inventory, provenance and license state, triggers/dependencies/relationships, skill text, project outcome feedback, and project-only exceptions.

### External skills

Read-only manifest validation, quarantine staging, content inspection, version comparison, manifest correction, license review, activation, rollback, and exact-version revocation.

### Maintenance

Local embedding model status and lifecycle, resource policy probe, owner-triggered maintenance jobs and cancellation, retention preview/apply, scope-purge preview/apply, and audit activity.

The dashboard is an owner control surface, not an agent-facing workspace. The owner session is created automatically on the loopback UI; scoped project selection, explicit confirmations, hash/CAS checks, verified-backup notices, and audit visibility remain part of the product behavior.

## Proposed information architecture

Use a small persistent navigation with seven destinations, reflecting the later chat and MCP-agent screens. Show one destination at a time; do not keep every workflow expanded in one scrolling page.

1. **Overview** — a concise status summary, selected scope, and clear links to the main tasks. Keep only the most useful four or five metrics prominent. Put technical counts such as edge count and database bytes in a quieter secondary area.
2. **Knowledge** — graph explorer and the selected node inspector. Keep search, pagination, and scope visible. Present evidence, revision history, pin state, and draft review in the inspector rather than as unrelated page-wide panels.
3. **Reviews** — conflict queue, similarity candidates, semantic review queue, compaction proposals, exact-duplicate merges, and available undo actions. Clearly label what is heuristic, what changes data, and what remains reversible.
4. **Skills** — Master Brain packs and skills, original starter-pack approval, external quarantine/import lifecycle, project outcome feedback, and project exceptions. Separate owner review from activation and routing status.
5. **Maintenance** — embedding model controls, resource policy and jobs, retention, scope purge, and audit activity. Keep destructive or storage-impacting actions visually distinct and behind the existing preview/confirmation sequence.

6. **Chat** -- saved, scope-bound Codex conversations with explicit consent and owner-confirmed proposals.
7. **Agents** -- Codex subscription-login status and scoped MCP credential management. Credentials remain displayed only once.

Keep the project selector and sign-out action in the persistent shell. Personal memory should be named plainly and must remain visually distinct from project scopes. Avoid adding Settings or Agent-management controls unless the backend already exposes the required behavior.

## Interaction and visual direction

- Start with a calm, readable layout: neutral surfaces, one primary accent, restrained status colors, clear spacing, and sentence-case headings. Reduce decorative lines, all-caps micro-labels, gradients, and accent colors competing for attention.
- Use a short page heading and one sentence that explains the current destination. Make the selected navigation item obvious and support keyboard navigation.
- Prefer summaries over raw metadata. For skill cards, show title, short description, pack/version, and review/active state first. Put source, license details, triggers, requirements, related skills, full instructions, and avoid guidance under a closed Details disclosure.
- Keep import JSON, project exception entry, maintenance overrides, and other infrequent forms collapsed until requested. Their labels and warnings must remain visible when expanded.
- Group actions beside the record they affect. Use plain action labels and show disabled states with a concise reason where possible.
- Provide consistent loading, empty, success, and error states. After an action, keep the user in the same destination and announce the result without moving focus unexpectedly.
- Keep long text readable with sensible line length. On small screens, stack controls and cards; never require horizontal scrolling for primary workflows.
- Preserve visible keyboard focus, semantic headings and labels, reduced-motion support, contrast, and screen-reader announcements for async status changes.
- Do not add external fonts, CDN assets, remote calls, analytics, or third-party UI dependencies. The dashboard is embedded and must continue to work offline under the current Content Security Policy.

## Non-negotiable behavior

- Preserve existing API routes, request bodies, scope filtering, list bounds, pagination, and all feature entry points unless a separately reviewed backend change is required.
- Similarity stays a read-only heuristic. It must not gain an automatic merge action.
- Skill content stays advisory and text-only. Review, license approval, activation, rollback, and revocation remain separate explicit states/actions.
- Conflict and semantic decisions retain their evidence, stale-state, backup, and owner-review requirements.
- Merge, retention, and purge continue to use their existing preview, hash/CAS, backup, confirmation, and undo constraints. Do not make destructive actions one-click.
- Do not introduce fake tray, startup, or summarizer controls; FR-18 is deferred by ADR-022.
- Do not load the full graph or remove server-side caps to make the interface appear simpler.

## Suggested implementation sequence

1. Inspect all dashboard markup, handlers, API calls, and current project CSS. Produce a feature-to-destination map using the inventory above; record any backend capability that is not currently represented.
2. Introduce the persistent shell, navigation, destination containers, active/selected state, and a concise overview. Preserve existing DOM IDs or update every corresponding handler in the same change.
3. Move existing panels into the seven destinations without changing their API contract. Verify every operation remains reachable before adding new visual treatments.
4. Reduce density within Skills and Reviews using compact cards, progressive disclosure, and clear action grouping. Keep safety explanations adjacent to the action they govern.
5. Refine responsive layouts, keyboard flow, focus management, accessibility announcements, and empty/error/loading states.
6. Update the dashboard source map and progress notes. Run repository gates only when the owner has entered the verification phase; perform browser visual QA with synthetic data and never use real project data for destructive-flow checks.

## Acceptance checklist for the next agent

- Every capability in the feature inventory has a visible, understandable destination and remains functional.
- Only one main destination is shown at a time; the page no longer presents a long wall of unrelated panels.
- The first screen answers: which scope is selected, what is the local store state, and where should the owner go next?
- Skill inventory cards are scannable without exposing full instructions and provenance for every item by default; details remain available on demand.
- Navigation works with mouse, keyboard, browser refresh, and a narrow viewport; focus and selected-state semantics remain correct.
- Scope changes refresh all scope-dependent content and do not reveal data from another project.
- Loading, empty, error, disabled, and success states are understandable in every destination.
- All destructive or irreversible paths retain their existing confirmation and backup behavior.
- No new network dependency or runtime is introduced; the page still works as the embedded loopback dashboard under CSP.
- Browser QA uses a synthetic isolated database and records viewport, browser, tested flows, and observed issues. The build under review must embed the current dashboard asset.

## Handoff prompt

Redesign the embedded LKE owner dashboard using this brief and the current PRD/security constraints. First map every existing dashboard feature and event handler to the proposed Overview, Knowledge, Reviews, Skills, and Maintenance destinations. Then implement the full frontend redesign in the embedded dashboard while preserving API contracts, scope isolation, bounded loading, owner-only actions, preview/backup/hash/confirmation safeguards, and all existing features. Keep similarity read-only, imported skills advisory/text-only, and FR-18 controls absent. Add no external assets or runtime. Finish with a feature-to-screen audit, update project documentation, and perform browser visual QA using isolated synthetic data when the owner authorizes verification. Report exact files, acceptance IDs, checks actually run, and any unverified flows.
