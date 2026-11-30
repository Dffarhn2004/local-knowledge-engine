# Windows quick start and MCP clients

This is an early preview guide for the public feature branch `codex/phase-0-bootstrap`. Linux/Windows CI compiles and tests the code, and Windows CI runs a packaged binary smoke check. Client setup syntax was cross-checked against official docs on 2026-11-30, but the examples have not been runtime-smoke-tested against installed Cursor, Codex CLI, or Claude Code versions.

## 1. Get the Windows binary or build it

After a successful workflow run that includes the Windows artifact step, open the repository's **Actions** tab, choose the latest **Rust checks** run for `codex/phase-0-bootstrap`, and download `lke-windows-x64-<commit>`. Extract the ZIP; it contains `lke.exe`, this guide, `SHA256SUMS.txt`, the Windows smoke script, and the routing benchmark script with its fixture guide, and the opt-in capture adapter guide. GitHub retains the test artifact for seven days. It is a preview binary, not a signed release.

To build from source instead, install the Rust stable toolchain and run in PowerShell:

```powershell
git clone --branch codex/phase-0-bootstrap --single-branch https://github.com/Dffarhn2004/local-knowledge-engine.git
cd local-knowledge-engine
cargo run --locked -- validate-seeds
cargo build --release --locked
$Lke = (Resolve-Path .\target\release\lke.exe).Path
```

If you downloaded the artifact, extract it and set `$Lke` to the extracted `lke.exe` path.

## 2. Initialize and register a test project

Use a synthetic or non-sensitive project for the first run. Initialization stores data under `%LOCALAPPDATA%\LKE` and prints the owner token once:

```powershell
& $Lke init
& $Lke doctor
```

Register the project directory. Copy the printed `scope=` UUID; the client must be granted this exact scope.

```powershell
& $Lke project register "C:\path\to\your\test-project" "Test project"
```

Issue one agent credential per client. Each credential is shown once; use the project `scope=` UUID from the previous command:

```powershell
$ProjectScope = Read-Host "Paste the project scope UUID from lke project register"
& $Lke agent add $ProjectScope "cursor"
& $Lke agent add $ProjectScope "codex"
& $Lke agent add $ProjectScope "claude"
```

Do not paste credentials into a checked-in file or command argument. Keep the returned credentials available only while setting the corresponding client environment variable. Use separate grants so one client can be revoked without rotating the others.

## 3. Start LKE

Keep this foreground process running while using a client:

```powershell
& $Lke serve
```

The dashboard is at [http://127.0.0.1:7890/](http://127.0.0.1:7890/). Sign in with the owner token from `lke init`. The MCP endpoint is `http://127.0.0.1:7890/mcp`; use this exact host because the server checks the Host header. Do not use `localhost`.

## 4. Connect a client

Set the token environment variable in the same PowerShell session that launches the client. Fully exit an already-running client first; otherwise it may reuse a process that does not have the new environment variable. The variable exists only in that shell and its child processes.

### Cursor

In the project root, create `.cursor/mcp.json`:

```json
{
  "mcpServers": {
    "lke": {
      "url": "http://127.0.0.1:7890/mcp",
      "headers": {
        "Authorization": "Bearer ${env:LKE_CURSOR_TOKEN}"
      }
    }
  }
}
```

Then set the credential and start Cursor from that same PowerShell session:

```powershell
$env:LKE_CURSOR_TOKEN = Read-Host "Paste the Cursor agent credential"
cursor .
agent mcp list
```

Cursor's environment-variable interpolation supports `${env:NAME}` in MCP headers. `agent mcp list` shows whether the configured server is ready. Restart Cursor after changing the environment or MCP configuration.

### Codex CLI

Set the credential, add the HTTP server, then start Codex from the same PowerShell session:

```powershell
$env:LKE_CODEX_TOKEN = Read-Host "Paste the Codex agent credential"
codex mcp add lke --url http://127.0.0.1:7890/mcp --bearer-token-env-var LKE_CODEX_TOKEN
codex mcp list
codex
```

Codex stores the environment-variable name in its local configuration; it reads the secret from the process environment when connecting.

### Claude Code

In the project root, create `.mcp.json`:

```json
{
  "mcpServers": {
    "lke": {
      "type": "http",
      "url": "http://127.0.0.1:7890/mcp",
      "headers": {
        "Authorization": "Bearer ${LKE_CLAUDE_TOKEN}"
      }
    }
  }
}
```

Set the credential and start Claude Code from the same PowerShell session:

```powershell
$env:LKE_CLAUDE_TOKEN = Read-Host "Paste the Claude Code agent credential"
claude
```

Claude Code expands environment variables in HTTP headers in `.mcp.json`. The file contains only the variable name, not the credential. Approve the project MCP server if prompted, then check `/mcp` inside Claude Code or run `claude mcp get lke` from PowerShell.

## 5. Verify and troubleshoot

From the extracted ZIP directory, run `.\preview-smoke.ps1` for a non-destructive check of initialization, database integrity, backup/restore, and dashboard startup. The script uses and deletes an isolated temporary data directory; it does not edit project files or MCP client configuration.

Open the client's MCP server view and confirm that `lke` is connected and its tools are listed. Try a read on the registered test project before allowing writes. If a connection fails:

- Confirm `lke serve` is still running and the URL is exactly `http://127.0.0.1:7890/mcp`.
- Check that the environment variable is set in the shell that launched the client. Restart the client after setting it.
- Reissue a credential if it was lost, then revoke the old agent with `lke agent revoke <agent-uuid>`.
- A `401` usually means the credential is missing, stale, or attached to another project scope. A `403` means the agent has no grant for the requested scope.
- Check the local dashboard for owner-side state. Do not include tokens in logs or screenshots.

To stop LKE, press `Ctrl+C` in the server terminal. The database stays in the local data directory. Use `lke backup` before testing lifecycle or deletion controls.

## Data boundary

LKE is local, but a connected cloud coding client may send retrieved project context to its model provider. Start with synthetic data and grant only the project scope needed by each agent. Keep the service bound to loopback; do not expose port 7890 to the network.

## Client documentation

Client configuration syntax can change. Check the official docs before adapting this guide:

- [Cursor MCP configuration](https://cursor.com/docs/mcp)
- [Codex MCP configuration](https://developers.openai.com/codex/mcp)
- [Claude Code MCP configuration](https://code.claude.com/docs/en/mcp)
