# Client capture adapters (opt-in)

These templates wire Cursor, Codex CLI, and Claude Code lifecycle hooks to
`lke capture hook <client>`. Installation is manual. LKE never installs hooks
on its own and never reads client transcript databases.

## Shared requirements

1. Grant one project write scope to a client-specific agent credential.
2. Export that credential only through a named environment variable
   (`LKE_CURSOR_TOKEN`, `LKE_CODEX_TOKEN`, or `LKE_CLAUDE_TOKEN`).
3. Set `LKE_CAPTURE_SCOPE` to that scope UUID and `LKE_BIN` to the `lke`
   executable.
4. Maintain a bounded summary JSON file at `LKE_CAPTURE_SUMMARY`
   (default `./lke-session-summary.json`). Create one with
   `lke capture template`.
5. Optional cadence: `LKE_CAPTURE_MIN_INTERVAL_SECS` (default 300) and
   `LKE_CAPTURE_MIN_BYTES_DELTA` (default 32).

Hook stdin may include `transcript_path`. The adapter ignores it.

## No-hook fallback

Keep using the generic CLI in `docs/CAPTURE_ADAPTERS.md`:
`template`, `start`, `checkpoint`, `end`, `handover`, `handovers`.

## Uninstall

Remove the project hook file entries and the copied scripts under
`.cursor/hooks`, `.codex/hooks`, or `.claude/hooks`. Delete any local
`lke-session-summary.json` you no longer need. Capture state under the LKE
data directory `run/capture/<client>/` can be removed after sessions end.

Schemas were cross-checked against official Cursor, Codex, and Claude Code
hook documentation on 2026-12-01. Installed-client runtime compatibility is
still unverified.
