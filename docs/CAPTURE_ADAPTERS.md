# Explicit capture adapter

LKE supports a generic, opt-in checkpoint command that a user-controlled hook or wrapper can invoke after an agent prepares a short summary. It does not inspect client databases, read conversation transcripts, install hooks, or start background jobs.

## Checkpoint an existing session

The agent must already have an active LKE session in the selected project scope. Set that agent's credential in the environment of the process that launches the hook. The credential value is never a command-line argument; pass only the variable name.

Example PowerShell flow:

```powershell
$env:LKE_CURSOR_TOKEN = Read-Host "Paste the Cursor agent credential"
& $Lke capture checkpoint "<project-scope-uuid>" "<session-id>" 0 "cursor-checkpoint-001" .\checkpoint-summary.json LKE_CURSOR_TOKEN
```

The session ID and expected sequence come from the active session. Use sequence `0` for its first checkpoint, then use the latest sequence returned by LKE. An idempotency key must be unique for each summary attempt. A stale sequence or reused key with different content is rejected.

## Summary format

The JSON file is bounded to 16 KiB at the CLI boundary and then validated against the existing 4 KiB session-summary limit. Only these summary fields are accepted:

```json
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
```

Fields are optional. Secret-like content, unsupported fields, invalid commit hashes, oversized entries, and control characters are rejected by the existing session validator. The command prints checkpoint metadata only, not the summary.

This command is an integration primitive, not a client hook installation. A client-specific adapter still needs to produce the summary and call this command at an explicit checkpoint. Do not pass raw transcripts as summaries.
