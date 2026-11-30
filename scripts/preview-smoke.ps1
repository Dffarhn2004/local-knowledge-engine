[CmdletBinding()]
param(
    [string]$BinaryPath = (Join-Path $PSScriptRoot "lke.exe")
)

$ErrorActionPreference = "Stop"
$binary = (Resolve-Path -LiteralPath $BinaryPath).Path
if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) {
    throw "LKE binary was not found."
}

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("lke-preview-smoke-" + [guid]::NewGuid().ToString("N"))
$dataRoot = Join-Path $tempRoot "data"
$oldDataDir = $env:LKE_DATA_DIR
$server = $null
$secondServer = $null
New-Item -ItemType Directory -Force -Path $tempRoot | Out-Null

try {
    $env:LKE_DATA_DIR = $dataRoot

    $null = & $binary init 2>&1
    if ($LASTEXITCODE -ne 0) {
        throw "LKE initialization failed."
    }

    $null = & $binary doctor 2>&1
    if ($LASTEXITCODE -ne 0) {
        throw "LKE database integrity check failed."
    }

    $backupPath = Join-Path $tempRoot "preview-smoke.sqlite3"
    $null = & $binary backup $backupPath 2>&1
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $backupPath -PathType Leaf)) {
        throw "LKE verified backup failed."
    }

    $null = & $binary restore $backupPath 2>&1
    if ($LASTEXITCODE -ne 0) {
        throw "LKE restore-to-scratch validation failed."
    }

    $stdoutPath = Join-Path $tempRoot "serve.stdout.log"
    $stderrPath = Join-Path $tempRoot "serve.stderr.log"
    $server = Start-Process -FilePath $binary -ArgumentList "serve" -PassThru -WindowStyle Hidden -RedirectStandardOutput $stdoutPath -RedirectStandardError $stderrPath

    $ready = $false
    for ($attempt = 0; $attempt -lt 30; $attempt++) {
        $server.Refresh()
        if ($server.HasExited) {
            throw "LKE server exited before the dashboard became available."
        }
        try {
            $response = Invoke-WebRequest -Uri "http://127.0.0.1:7890/" -UseBasicParsing -TimeoutSec 2
            if ([int]$response.StatusCode -eq 200 -and $response.Content.Length -gt 0) {
                $ready = $true
                break
            }
        } catch {
            # The listener may need a short startup window.
        }
        Start-Sleep -Milliseconds 500
    }
    if (-not $ready) {
        throw "LKE dashboard did not return HTTP 200."
    }

    $secondStdout = Join-Path $tempRoot "second.stdout.log"
    $secondStderr = Join-Path $tempRoot "second.stderr.log"
    $secondServer = Start-Process -FilePath $binary -ArgumentList "serve" -PassThru -WindowStyle Hidden -RedirectStandardOutput $secondStdout -RedirectStandardError $secondStderr
    if (-not $secondServer.WaitForExit(5000)) {
        Stop-Process -Id $secondServer.Id -Force -ErrorAction SilentlyContinue
        throw "A second LKE server unexpectedly stayed active on the occupied local port."
    }
    $server.Refresh()
    if ($server.HasExited) {
        throw "The original LKE server stopped during the second-instance check."
    }

    Write-Host "PASS: init, doctor, backup, restore, local dashboard, and second-instance refusal."
} finally {
    if ($secondServer) {
        $secondServer.Refresh()
        if (-not $secondServer.HasExited) {
            Stop-Process -Id $secondServer.Id -Force -ErrorAction SilentlyContinue
        }
    }
    if ($server) {
        $server.Refresh()
        if (-not $server.HasExited) {
            Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue
        }
    }
    if ($null -eq $oldDataDir) {
        Remove-Item Env:LKE_DATA_DIR -ErrorAction SilentlyContinue
    } else {
        $env:LKE_DATA_DIR = $oldDataDir
    }
    Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
}
