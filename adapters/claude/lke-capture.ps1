# Opt-in Claude Code → LKE capture bridge.
# Requires: LKE_CAPTURE_SCOPE, LKE_CLAUDE_TOKEN, LKE_CAPTURE_SUMMARY, LKE_BIN.
# Never opens transcript_path from hook stdin.
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet("SessionStart", "PreCompact", "Stop", "SessionEnd")]
    [string]$Event
)

$ErrorActionPreference = "Stop"
$stdin = [Console]::In.ReadToEnd()
if ([string]::IsNullOrWhiteSpace($stdin)) {
    $payload = @{ hook_event_name = $Event } | ConvertTo-Json -Compress
} else {
    $obj = $stdin | ConvertFrom-Json
    if (-not $obj.hook_event_name) { $obj | Add-Member -NotePropertyName hook_event_name -NotePropertyValue $Event -Force }
    $payload = $obj | ConvertTo-Json -Compress -Depth 8
}

if (-not $env:LKE_BIN) { throw "Set LKE_BIN to the lke executable path" }
if (-not $env:LKE_CAPTURE_SCOPE) { throw "Set LKE_CAPTURE_SCOPE to the granted project scope UUID" }
if (-not $env:LKE_CLAUDE_TOKEN) { throw "Set LKE_CLAUDE_TOKEN in the shell that launches Claude Code" }
if (-not $env:LKE_CAPTURE_TOKEN_ENV) { $env:LKE_CAPTURE_TOKEN_ENV = "LKE_CLAUDE_TOKEN" }
if (-not $env:LKE_CAPTURE_SUMMARY) {
    $env:LKE_CAPTURE_SUMMARY = Join-Path (Get-Location) "lke-session-summary.json"
}

$payload | & $env:LKE_BIN capture hook claude
exit $LASTEXITCODE
