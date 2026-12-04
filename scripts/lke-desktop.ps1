param(
    [switch]$InstallShortcut,
    [string]$LkeExe = ""
)
$ErrorActionPreference = 'Stop'

function Show-DesktopError([string]$message) {
    [Console]::Error.WriteLine($message)
    try {
        Add-Type -AssemblyName PresentationFramework
        [void][System.Windows.MessageBox]::Show($message, 'Kaitnalar', 'OK', 'Error')
    } catch { }
}

try {
    if ($InstallShortcut) {
        $desktop = [Environment]::GetFolderPath('Desktop')
        $shell = New-Object -ComObject WScript.Shell
        $shortcut = $shell.CreateShortcut((Join-Path $desktop 'Kaitnalar.lnk'))
        $shortcut.TargetPath = (Join-Path $PSHOME 'powershell.exe')
        $shortcut.Arguments = '-NoProfile -WindowStyle Hidden -File "' + $PSCommandPath + '"'
        if ($LkeExe) { $shortcut.Arguments += ' -LkeExe "' + $LkeExe + '"' }
        $shortcut.WorkingDirectory = (Split-Path -Parent $PSCommandPath)
        $shortcut.Description = 'Open Kaitnalar desktop workspace'
        $iconPath = Join-Path $PSScriptRoot '..\assets\dashboard\brand-mark.ico'
        if (Test-Path -LiteralPath $iconPath -PathType Leaf) {
            $shortcut.IconLocation = (Resolve-Path -LiteralPath $iconPath).Path
        }
        $shortcut.Save()
        Write-Output "Desktop shortcut created: $($shortcut.FullName)"
        exit 0
    }

    $candidates = @()
    if ($LkeExe) { $candidates += $LkeExe }
    $candidates += @(
        (Join-Path $PSScriptRoot '..\lke.exe'),
        (Join-Path $PSScriptRoot '..\target\release\lke.exe'),
        (Join-Path $PSScriptRoot '..\target\codex-dashboard\release\lke.exe')
    )
    $binary = $candidates | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
    if (-not $binary) { throw 'lke.exe was not found. Build the release binary or pass -LkeExe <absolute path>.' }
    $binary = (Resolve-Path -LiteralPath $binary).Path

    $edgePaths = @(
        (Get-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\App Paths\msedge.exe' -ErrorAction SilentlyContinue).'(default)',
        (Get-ItemProperty -Path 'HKLM:\Software\Microsoft\Windows\CurrentVersion\App Paths\msedge.exe' -ErrorAction SilentlyContinue).'(default)',
        (Join-Path ${env:ProgramFiles(x86)} 'Microsoft\Edge\Application\msedge.exe'),
        (Join-Path $env:ProgramFiles 'Microsoft\Edge\Application\msedge.exe')
    )
    $edge = $edgePaths | Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } | Select-Object -First 1
    if (-not $edge) { throw 'Microsoft Edge was not found. Install Edge to open the standalone desktop window.' }

    $dataRoot = if ($env:LKE_DATA_DIR) { $env:LKE_DATA_DIR } else { Join-Path $env:LOCALAPPDATA 'LKE' }
    $db = Join-Path $dataRoot 'data\knowledge.sqlite3'
    $url = 'http://127.0.0.1:7890/?desktop=1#/knowledge/notes'
    $started = $null
    $ready = $false
    try {
        try {
            $health = Invoke-WebRequest -Uri 'http://127.0.0.1:7890/health' -UseBasicParsing -TimeoutSec 2
            $ready = $health.StatusCode -eq 200
        } catch { }
        if (-not $ready) {
            if (-not (Test-Path -LiteralPath $db -PathType Leaf)) {
                & $binary init
                if ($LASTEXITCODE -ne 0) { throw 'Initial setup failed. Run lke.exe init in a terminal for details.' }
            }
            $started = Start-Process -FilePath $binary -ArgumentList 'serve' -WindowStyle Hidden -PassThru
            for ($attempt = 0; $attempt -lt 50; $attempt++) {
                if ($started.HasExited) { throw 'LKE server exited before the desktop window was ready. Run lke.exe init and lke.exe doctor.' }
                try {
                    $health = Invoke-WebRequest -Uri 'http://127.0.0.1:7890/health' -UseBasicParsing -TimeoutSec 2
                    if ($health.StatusCode -eq 200) { $ready = $true; break }
                } catch { }
                Start-Sleep -Milliseconds 200
            }
            if (-not $ready) { throw 'LKE did not start within 10 seconds. Check that port 7890 is free.' }
        }
        $profile = Join-Path $env:LOCALAPPDATA 'LKE\desktop-window'
        [void](New-Item -Path $profile -ItemType Directory -Force)
        $arguments = '--app="' + $url + '" --user-data-dir="' + $profile + '" --no-first-run'
        Start-Process -FilePath $edge -ArgumentList $arguments -Wait
    } finally {
        if ($started -and -not $started.HasExited) { Stop-Process -Id $started.Id -ErrorAction SilentlyContinue }
    }
} catch {
    Show-DesktopError $_.Exception.Message
    exit 2
}
