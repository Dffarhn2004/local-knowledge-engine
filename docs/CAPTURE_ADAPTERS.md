# Explicit capture adapter

LKE supports a generic, opt-in command-line adapter that a user-controlled hook or wrapper can call at lifecycle boundaries. It does not inspect client databases, read conversation transcripts, install hooks, or start background jobs. The adapter stores only summaries explicitly supplied by the caller.

Set the agent credential in the environment of the process that launches the hook. Pass only the environment variable's name to LKE; never pass the credential as a command-line argument. The agent must have a write grant for the selected project scope.

## Create a summary file

Generate a starter JSON file in the current directory. The command refuses to overwrite an existing file:

~~~powershell
& $Lke capture template .\session-summary.json
~~~

Edit the summary before passing it to checkpoint or end. The template is only a starting point; validation metadata must describe what actually happened.

## Start a session

~~~powershell
$env:LKE_CURSOR_TOKEN = Read-Host "Paste the Cursor agent credential"
& $Lke capture start "<project-scope-uuid>" "Implement the requested change" "cursor-start-001" LKE_CURSOR_TOKEN "feature/example"
~~~

The optional final arguments are branch and commit SHA, in that order. The command returns a session ID and initial sequence (0). Use an idempotency key that is unique for this start attempt.

## Save a checkpoint

Prepare a small JSON summary file, then call the adapter with the session ID and its latest sequence:

~~~powershell
& $Lke capture checkpoint "<project-scope-uuid>" "<session-id>" 0 "cursor-checkpoint-001" .\checkpoint-summary.json LKE_CURSOR_TOKEN
~~~

The first checkpoint uses expected sequence 0. Each successful checkpoint advances the sequence; use the returned sequence for the next checkpoint. A stale sequence or reuse of an idempotency key with different content is rejected.

## End the session and create a handover

The final summary is saved as the closing checkpoint and handover:

~~~powershell
& $Lke capture end "<project-scope-uuid>" "<session-id>" 1 .\final-summary.json partial "cursor-end-001" LKE_CURSOR_TOKEN
~~~

Use **complete** when the goal is done or **partial** when work remains. Supply the latest sequence returned by the preceding start/checkpoint call. The result contains the handover ID. Another authorized agent in the same scope can resume using LKE's session handover tools.

## Read a handover

The end command returns both the session ID and handover ID. An authorized receiving agent can retrieve the latest handover for that session with a read-granted credential:

~~~powershell
& $Lke capture handover "<project-scope-uuid>" "<session-id>" LKE_CODEX_TOKEN
~~~

The command prints the validated summary and source metadata as JSON so the receiving client or wrapper can provide that handoff context. It requires read access to the same scope and does not close or modify the session.

## Discover recent handovers

A receiving agent can list recent handovers in its granted scope and choose a session to resume:

~~~powershell
& $Lke capture handovers "<project-scope-uuid>" LKE_CODEX_TOKEN 10
~~~

The optional final value is a limit from 1 to 50 (default 10). Results contain validated summaries and are written to stdout as JSON. The command requires read access to the scope.

## Summary format

The JSON file is bounded to 16 KiB at the CLI boundary and then validated against the existing 4 KiB session-summary limit. Only these summary fields are accepted:

~~~json
{
  "goal": "Implement the requested API change",
  "completed": ["Added the handler"],
  "pending": ["Connect the dashboard"],
  "blockers": [],
  "decisions": ["Kept the operation project-scoped"],
  "affected_paths": ["src/api.rs"],
  "validation": {
    "command": "cargo test",
    "result": "not run by request"
  },
  "next_action": "Review the implementation"
}
~~~

Fields are optional. Secret-like content, unsupported fields, invalid commit hashes, oversized entries, and control characters are rejected by the existing session validator. Commands print IDs and lifecycle metadata only, never summary contents. Do not pass raw transcripts as summaries.

This is a generic integration primitive, not a client hook installation. A client-specific adapter still needs to produce a summary and call the relevant command at explicit lifecycle boundaries. Hook wiring and installed-client compatibility remain unverified.
