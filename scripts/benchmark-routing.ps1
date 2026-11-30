[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string] $FixturePath,

    [string] $LkeExecutable = "lke.exe",

    [ValidateRange(1, 20)]
    [int] $Repeats = 5,

    [string] $OutputPath = "routing-benchmark.json"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Get-Percentile {
    param(
        [double[]] $Values,
        [ValidateRange(1, 100)]
        [int] $Percentile
    )

    if ($null -eq $Values -or $Values.Count -eq 0) {
        return $null
    }

    $sorted = @($Values | Sort-Object)
    $rank = [Math]::Ceiling($sorted.Count * $Percentile / 100.0)
    $index = [Math]::Max(0, [Math]::Min($sorted.Count - 1, [int]$rank - 1))
    return [double]$sorted[$index]
}

function Get-AverageOrNull {
    param([object[]] $Values)

    $numbers = @(
        $Values |
            Where-Object { $null -ne $_ } |
            ForEach-Object { [double]$_ }
    )
    if ($numbers.Count -eq 0) {
        return $null
    }

    return [double](($numbers | Measure-Object -Average).Average)
}

$fixtureItem = Get-Item -LiteralPath $FixturePath -ErrorAction Stop
if (-not $fixtureItem.PSIsContainer -or $fixtureItem.Length -gt 1MB) {
    throw "Fixture must be a file no larger than 1 MiB."
}
$resolvedFixture = $fixtureItem.FullName

$command = Get-Command -Name $LkeExecutable -CommandType Application -ErrorAction Stop
$executablePath = $command.Source
$executableHash = (Get-FileHash -LiteralPath $executablePath -Algorithm SHA256).Hash.ToLowerInvariant()
$versionOutput = @(& $executablePath --version 2>&1)
$versionExitCode = $LASTEXITCODE
$lkeVersion = $null
if ($versionExitCode -eq 0) {
    $lkeVersion = [string]::Join(" ", $versionOutput).Trim()
}
$fixtureHash = (Get-FileHash -LiteralPath $resolvedFixture -Algorithm SHA256).Hash.ToLowerInvariant()

$targetPath = [System.IO.Path]::GetFullPath($OutputPath)
if (Test-Path -LiteralPath $targetPath) {
    throw "Output already exists; choose a new path: $targetPath"
}
$targetDirectory = [System.IO.Path]::GetDirectoryName($targetPath)
if (-not (Test-Path -LiteralPath $targetDirectory -PathType Container)) {
    throw "Output directory does not exist: $targetDirectory"
}

$osCaption = $null
$cpuName = $null
$totalMemoryBytes = $null
$systemDiskFreeBytes = $null
$activePowerScheme = $null
try {
    $osCaption = (Get-CimInstance -ClassName Win32_OperatingSystem).Caption
    $computer = Get-CimInstance -ClassName Win32_ComputerSystem
    $cpuName = (Get-CimInstance -ClassName Win32_Processor |
        Select-Object -First 1 -ExpandProperty Name)
    $totalMemoryBytes = [long]$computer.TotalPhysicalMemory

    $systemDrive = [System.IO.Path]::GetPathRoot($env:SystemRoot).TrimEnd([char]92)
    $disk = Get-CimInstance -ClassName Win32_LogicalDisk -Filter "DeviceID='$systemDrive'"
    if ($null -ne $disk) {
        $systemDiskFreeBytes = [long]$disk.FreeSpace
    }

    $powerConfig = Join-Path $env:SystemRoot "System32\powercfg.exe"
    if (Test-Path -LiteralPath $powerConfig) {
        $powerOutput = @(& $powerConfig /getactivescheme 2>$null)
        if ($LASTEXITCODE -eq 0) {
            $activePowerScheme = [string]::Join(" ", $powerOutput).Trim()
        }
    }
} catch {
    # Hardware metadata is optional; benchmark results remain usable without it.
}

$runs = @()
for ($iteration = 1; $iteration -le $Repeats; $iteration++) {
    $timer = [System.Diagnostics.Stopwatch]::StartNew()
    $nativeOutput = @(& $executablePath skill evaluate $resolvedFixture 2>&1)
    $exitCode = $LASTEXITCODE
    $timer.Stop()

    if ($exitCode -ne 0) {
        $diagnostic = [string]::Join(
            [Environment]::NewLine,
            [string[]]@($nativeOutput | ForEach-Object { $_.ToString() })
        )
        throw "lke skill evaluate failed on repetition $iteration with exit code $exitCode. $diagnostic"
    }

    $jsonText = [string]::Join(
        [Environment]::NewLine,
        [string[]]@($nativeOutput | ForEach-Object { $_.ToString() })
    )
    $evaluation = ConvertFrom-Json -InputObject $jsonText -ErrorAction Stop
    $metrics = $evaluation.metrics
    if ($null -eq $metrics -or $null -eq $metrics.average_routing_time_us) {
        throw "Routing evaluation output is missing latency metrics."
    }

    $macroPrecision = $null
    if ($null -ne $metrics.macro_precision_at_4) {
        $macroPrecision = [double]$metrics.macro_precision_at_4
    }
    $macroRecall = $null
    if ($null -ne $metrics.macro_recall) {
        $macroRecall = [double]$metrics.macro_recall
    }

    $runs += [PSCustomObject]@{
        iteration = $iteration
        wall_clock_ms = [Math]::Round($timer.Elapsed.TotalMilliseconds, 3)
        case_count = [int]$evaluation.case_count
        macro_precision_at_4 = $macroPrecision
        macro_recall = $macroRecall
        exact_match_rate = [double]$metrics.exact_match_rate
        expected_label_availability = $metrics.expected_label_availability
        average_routing_time_us = [double]$metrics.average_routing_time_us
        p50_routing_time_us = [double]$metrics.p50_routing_time_us
        p95_routing_time_us = [double]$metrics.p95_routing_time_us
        maximum_routing_time_us = [double]$metrics.maximum_routing_time_us
    }
}

$averageRuns = @($runs | ForEach-Object { [double]$_.average_routing_time_us })
$p95Runs = @($runs | ForEach-Object { [double]$_.p95_routing_time_us })
$wallClockRuns = @($runs | ForEach-Object { [double]$_.wall_clock_ms })
$report = [PSCustomObject]@{
    schema_version = 1
    measured_at_utc = [DateTime]::UtcNow.ToString("o")
    fixture_name = [System.IO.Path]::GetFileName($resolvedFixture)
    fixture_bytes = [long]$fixtureItem.Length
    fixture_sha256 = $fixtureHash
    executable_sha256 = $executableHash
    lke_version = $lkeVersion
    repeats = $Repeats
    environment = [PSCustomObject]@{
        operating_system = $osCaption
        processor = $cpuName
        total_memory_bytes = $totalMemoryBytes
        system_disk_free_bytes_before_run = $systemDiskFreeBytes
        active_power_scheme = $activePowerScheme
        powershell_version = $PSVersionTable.PSVersion.ToString()
    }
    run_summaries = $runs
    summary = [PSCustomObject]@{
        average_macro_precision_at_4 = Get-AverageOrNull @($runs | ForEach-Object { $_.macro_precision_at_4 })
        average_macro_recall = Get-AverageOrNull @($runs | ForEach-Object { $_.macro_recall })
        average_exact_match_rate = Get-AverageOrNull @($runs | ForEach-Object { $_.exact_match_rate })
        average_route_time_across_runs_us = [Math]::Round((Get-AverageOrNull $averageRuns), 3)
        p50_of_run_p95_route_time_us = Get-Percentile -Values $p95Runs -Percentile 50
        p95_of_run_p95_route_time_us = Get-Percentile -Values $p95Runs -Percentile 95
        average_process_wall_clock_ms = [Math]::Round((Get-AverageOrNull $wallClockRuns), 3)
    }
    fixture_text_included = $false
    notes = @(
        "Route latency comes from the in-process timer and excludes executable startup, fixture loading, and client transport.",
        "Wall-clock time includes starting lke and loading the fixture.",
        "Use the same executable and fixture hashes when comparing runs; this script does not activate skills or modify the LKE database."
    )
}

$json = ConvertTo-Json -InputObject $report -Depth 8
$tempPath = "$targetPath.tmp-$([Guid]::NewGuid().ToString('N'))"
try {
    [System.IO.File]::WriteAllText(
        $tempPath,
        $json,
        [System.Text.UTF8Encoding]::new($false)
    )
    [System.IO.File]::Move($tempPath, $targetPath)
} finally {
    if (Test-Path -LiteralPath $tempPath) {
        Remove-Item -LiteralPath $tempPath -Force
    }
}

Write-Output "Wrote $Repeats routing evaluation summaries to $targetPath"
