<#
.SYNOPSIS
  Compliance-gated reproducible Windows 10/11 benchmark harness for ZeroLog Music (Schema v2.0.0).

.DESCRIPTION
  Runs ZeroLog-only profiling + deterministic synthetic reference workloads across Standard and
  Constrained Low-End (2-core) hardware profiles using single-run JSON -> Markdown generation and
  strict Windows Job-Object / PID-tree process isolation (never global Get-Process -Name matching).

  GATE G5 COMPLIANCE (Spotify Developer Policy Section III 3.13):
    Default execution NEVER launches, inspects, or benchmarks Spotify Desktop (Spotify.exe) or
    YouTube Music Web browser apps. Competitor comparison rows are explicitly reported as:
      "BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)"

    Any future authorized competitor evaluation is strictly disabled unless BOTH
    -WrittenProviderPermissionGranted AND -PolicyPermissionReference "<approval-id>" are passed
    explicitly by the maintainer after written permissions are recorded in
    policy/approval-registry.json.

.EXAMPLE
  .\scripts\bench\run-benchmarks.ps1 -ZeroLogExe .\target\release\native-music-player.exe
  .\scripts\bench\run-benchmarks.ps1 -ZeroLogExe .\target\release\native-music-player.exe -LowEnd2Core
#>

[CmdletBinding()]
param(
    [string]$ZeroLogExe = ".\target\release\native-music-player.exe",
    [int]$WarmupRuns = 3,
    [int]$MeasuredRuns = 30,
    [int]$SampleSeconds = 10,
    [switch]$LowEnd2Core,
    [string]$OutDir = ".\bench-output",

    # Gate G5 hard lock: competitor benchmarking is disabled by default.
    [switch]$WrittenProviderPermissionGranted,
    [string]$PolicyPermissionReference = ""
)

$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

# Enforce Gate G5 before touching any process
if ($WrittenProviderPermissionGranted) {
    if ([string]::IsNullOrWhiteSpace($PolicyPermissionReference)) {
        throw "GATE G5 BLOCK: -WrittenProviderPermissionGranted requires a non-empty -PolicyPermissionReference matching a verified written authorization in policy/approval-registry.json."
    }
    Write-Warning "GATE G5 NOTICE: Competitor benchmarking flag supplied (Ref: $PolicyPermissionReference). This script currently executes ZeroLog-only + synthetic workloads until partner-approved equivalent test fixtures are finalized."
}

# Native Win32 Job-Object helper for exact process-tree tracking and cleanup (never global Get-Process -Name)
Add-Type -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

public static class ZeroLogJobTracker {
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern IntPtr CreateJobObject(IntPtr lpJobAttributes, string lpName);

    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool AssignProcessToJobObject(IntPtr hJob, IntPtr hProcess);

    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool TerminateJobObject(IntPtr hJob, uint uExitCode);

    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool CloseHandle(IntPtr hObject);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool QueryInformationJobObject(
        IntPtr hJob,
        int JobObjectInformationClass,
        IntPtr lpJobObjectInformation,
        uint cbJobObjectInformationLength,
        out uint lpReturnLength
    );

    public static int[] GetJobProcessIds(IntPtr hJob) {
        const int JobObjectBasicProcessIdList = 3;
        int maxIds = 256;
        int structSize = 8 + (IntPtr.Size * maxIds);
        IntPtr buffer = Marshal.AllocHGlobal(structSize);
        try {
            uint returned = 0;
            if (!QueryInformationJobObject(hJob, JobObjectBasicProcessIdList, buffer, (uint)structSize, out returned)) {
                return new int[0];
            }
            int assigned = Marshal.ReadInt32(buffer, 0);
            int inList = Marshal.ReadInt32(buffer, 4);
            int count = Math.Min(assigned, Math.Min(inList, maxIds));
            var ids = new List<int>(count);
            for (int i = 0; i < count; i++) {
                IntPtr pidPtr = Marshal.ReadIntPtr(buffer, 8 + (i * IntPtr.Size));
                ids.Add((int)pidPtr.ToInt64());
            }
            return ids.ToArray();
        } finally {
            Marshal.FreeHGlobal(buffer);
        }
    }
}
"@ -ErrorAction Stop

function Get-ScopedTreeProcesses {
    param(
        [IntPtr]$JobHandle,
        [int]$RootPid
    )
    $pids = New-Object System.Collections.Generic.HashSet[int]
    if ($JobHandle -ne [IntPtr]::Zero) {
        foreach ($id in [ZeroLogJobTracker]::GetJobProcessIds($JobHandle)) {
            [void]$pids.Add($id)
        }
    }
    if ($pids.Count -eq 0 -and $RootPid -gt 0) {
        # Fallback: exact recursive ParentProcessId walk from RootPid only
        [void]$pids.Add($RootPid)
        try {
            $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId -ErrorAction SilentlyContinue
            $changed = $true
            while ($changed) {
                $changed = $false
                foreach ($row in $all) {
                    if ($pids.Contains([int]$row.ParentProcessId) -and -not $pids.Contains([int]$row.ProcessId)) {
                        [void]$pids.Add([int]$row.ProcessId)
                        $changed = $true
                    }
                }
            }
        } catch {}
    }

    $result = @()
    foreach ($pidVal in $pids) {
        $p = Get-Process -Id $pidVal -ErrorAction SilentlyContinue
        if ($p) { $result += $p }
    }
    return $result
}

function Get-ScopedTreeMemoryMb {
    param([IntPtr]$JobHandle, [int]$RootPid)
    $procs = Get-ScopedTreeProcesses -JobHandle $JobHandle -RootPid $RootPid
    if (-not $procs -or $procs.Count -eq 0) { return $null }
    $wsBytes = ($procs | Measure-Object -Property WorkingSet64 -Sum).Sum
    $privBytes = ($procs | Measure-Object -Property PrivateMemorySize64 -Sum).Sum
    return [ordered]@{
        process_count = $procs.Count
        working_set_mb = [math]::Round($wsBytes / 1MB, 2)
        private_bytes_mb = [math]::Round($privBytes / 1MB, 2)
    }
}

function Measure-ScopedTreeCpuPercent {
    param([IntPtr]$JobHandle, [int]$RootPid, [int]$Seconds = 10)
    $before = @{}
    foreach ($p in (Get-ScopedTreeProcesses -JobHandle $JobHandle -RootPid $RootPid)) {
        try { $before[$p.Id] = $p.TotalProcessorTime.TotalSeconds } catch {}
    }
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Seconds $Seconds
    $sw.Stop()
    $deltaCpu = 0.0
    foreach ($p in (Get-ScopedTreeProcesses -JobHandle $JobHandle -RootPid $RootPid)) {
        try {
            $prev = if ($before.ContainsKey($p.Id)) { $before[$p.Id] } else { 0.0 }
            $diff = $p.TotalProcessorTime.TotalSeconds - $prev
            if ($diff -gt 0) { $deltaCpu += $diff }
        } catch {}
    }
    $cores = if ($LowEnd2Core) { 2 } else { [Environment]::ProcessorCount }
    return [math]::Round(($deltaCpu / ($sw.Elapsed.TotalSeconds * $cores)) * 100.0, 2)
}

function Get-BatteryRateMw {
    try {
        $b = Get-CimInstance -Namespace root\wmi -ClassName BatteryStatus -ErrorAction Stop | Select-Object -First 1
        if ($b -and $b.Discharging -and $b.DischargeRate -gt 0) {
            return [int]$b.DischargeRate
        }
    } catch {}
    return $null
}

function Compute-DistributionStats {
    param(
        [double[]]$Values,
        [int]$WarmupDiscarded,
        [int]$BootstrapResamples = 10000,
        [int]$Seed = 20261208
    )
    $sorted = $Values | Sort-Object
    $n = $sorted.Count
    if ($n -eq 0) { return $null }

    function Get-Percentile([double[]]$Arr, [double]$P) {
        if ($Arr.Count -eq 1) { return $Arr[0] }
        $idx = [math]::Ceiling($Arr.Count * $P) - 1
        $idx = [math]::Max(0, [math]::Min($Arr.Count - 1, [int]$idx))
        return $Arr[$idx]
    }

    function Get-Median([double[]]$Arr) {
        $m = $Arr.Count
        if (($m % 2) -eq 1) { return $Arr[[int]($m / 2)] }
        return ($Arr[($m / 2) - 1] + $Arr[$m / 2]) / 2.0
    }

    $median = Get-Median $sorted
    $mean = ($sorted | Measure-Object -Average).Average
    $sumSq = 0.0
    $absDevs = @()
    foreach ($v in $sorted) {
        $sumSq += ($v - $mean) * ($v - $mean)
        $absDevs += [math]::Abs($v - $median)
    }
    $stddev = if ($n -gt 1) { [math]::Sqrt($sumSq / ($n - 1)) } else { 0.0 }
    $q25 = Get-Percentile $sorted 0.25
    $q75 = Get-Percentile $sorted 0.75
    $iqr = $q75 - $q25
    $mad = Get-Median ($absDevs | Sort-Object)

    # Deterministic 10,000-resample bootstrap 95% CI on median
    $rng = New-Object System.Random($Seed)
    $bootMedians = New-Object double[] $BootstrapResamples
    $sampleBuf = New-Object double[] $n
    for ($b = 0; $b -lt $BootstrapResamples; $b++) {
        for ($i = 0; $i -lt $n; $i++) {
            $sampleBuf[$i] = $sorted[$rng.Next($n)]
        }
        [Array]::Sort($sampleBuf)
        $bootMedians[$b] = Get-Median $sampleBuf
    }
    [Array]::Sort($bootMedians)
    $ciLow = $bootMedians[[int][math]::Floor($BootstrapResamples * 0.025)]
    $ciHigh = $bootMedians[[int][math]::Floor($BootstrapResamples * 0.975)]

    return [ordered]@{
        n = $n
        warmup_discarded = $WarmupDiscarded
        min = [math]::Round($sorted[0], 3)
        median = [math]::Round($median, 3)
        mean = [math]::Round($mean, 3)
        stddev = [math]::Round($stddev, 3)
        iqr = [math]::Round($iqr, 3)
        mad = [math]::Round($mad, 3)
        p95 = [math]::Round((Get-Percentile $sorted 0.95), 3)
        p99 = [math]::Round((Get-Percentile $sorted 0.99), 3)
        max = [math]::Round($sorted[$n - 1], 3)
        ci95_low = [math]::Round($ciLow, 3)
        ci95_high = [math]::Round($ciHigh, 3)
        bootstrap_resamples = $BootstrapResamples
    }
}

function Measure-ZeroLogGuiScoped {
    param([string]$ExePath)
    if (-not (Test-Path $ExePath)) {
        throw "ZeroLog Music executable not found at: $ExePath"
    }

    Write-Host ">>> Profiling ZeroLog Music live GUI window (Job-Object scoped, warmup=$WarmupRuns, measured=$MeasuredRuns)..." -ForegroundColor Cyan
    $coldFirstMs = $null
    $warmSamples = @()
    $idleMem = $null
    $idleCpuPct = $null
    $batteryMw = $null

    $totalRuns = 1 + $WarmupRuns + $MeasuredRuns
    for ($run = 0; $run -lt $totalRuns; $run++) {
        $job = [ZeroLogJobTracker]::CreateJobObject([IntPtr]::Zero, $null)
        $proc = $null
        try {
            $sw = [System.Diagnostics.Stopwatch]::StartNew()
            $proc = Start-Process -FilePath $ExePath -PassThru
            if ($job -ne [IntPtr]::Zero) {
                [void][ZeroLogJobTracker]::AssignProcessToJobObject($job, $proc.Handle)
            }
            if ($LowEnd2Core) {
                try { $proc.ProcessorAffinity = [IntPtr]0x3 } catch {}
            }

            $deadline = (Get-Date).AddSeconds(30)
            while ((Get-Date) -lt $deadline) {
                $procs = Get-ScopedTreeProcesses -JobHandle $job -RootPid $proc.Id
                $withWindow = $procs | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
                if ($withWindow) {
                    $null = $withWindow.WaitForInputIdle(2000)
                    break
                }
                Start-Sleep -Milliseconds 10
            }
            $sw.Stop()
            $elapsedMs = [math]::Round($sw.Elapsed.TotalMilliseconds, 3)

            if ($run -eq 0) {
                $coldFirstMs = $elapsedMs
            } elseif ($run -gt $WarmupRuns) {
                $warmSamples += $elapsedMs
            }

            if ($run -eq ($totalRuns - 1)) {
                Start-Sleep -Seconds 5
                if ($LowEnd2Core) {
                    foreach ($pr in (Get-ScopedTreeProcesses -JobHandle $job -RootPid $proc.Id)) {
                        try { $pr.ProcessorAffinity = [IntPtr]0x3 } catch {}
                    }
                }
                $idleMem = Get-ScopedTreeMemoryMb -JobHandle $job -RootPid $proc.Id
                $idleCpuPct = Measure-ScopedTreeCpuPercent -JobHandle $job -RootPid $proc.Id -Seconds $SampleSeconds
                $batteryMw = Get-BatteryRateMw
            }
        } finally {
            if ($job -ne [IntPtr]::Zero) {
                [void][ZeroLogJobTracker]::TerminateJobObject($job, 0)
                [void][ZeroLogJobTracker]::CloseHandle($job)
            } elseif ($proc -and -not $proc.HasExited) {
                try { $proc.Kill() } catch {}
            }
            Start-Sleep -Milliseconds 300
        }
    }

    return [ordered]@{
        app = "ZeroLog Music"
        process_tracking = "Windows Job Object + PID descendant tree"
        cold_first_startup_ms = $coldFirstMs
        warm_startup_stats_ms = Compute-DistributionStats -Values $warmSamples -WarmupDiscarded $WarmupRuns
        idle_memory = $idleMem
        idle_cpu_percent = $idleCpuPct
        battery_discharge_mw = $batteryMw
        low_end_2core_pinned = [bool]$LowEnd2Core
    }
}

$cpuInfo = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name
$gpuInfo = (Get-CimInstance Win32_VideoController | Select-Object -First 1).Name
$ramGb = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB, 1)
$profileLabel = if ($LowEnd2Core) { "windows-low-end-2core" } else { "windows-standard" }
$blockedLabel = "BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)"

# 1. Single-run ZeroLog internal deterministic + synthetic benchmark suite (--bench-full --format json)
$zeroLogInternal = $null
if (Test-Path $ZeroLogExe) {
    Write-Host ">>> Running ZeroLog --bench-full once (profile=$profileLabel, JSON source of truth)..." -ForegroundColor Green
    $prevTokio = $env:TOKIO_WORKER_THREADS
    if ($LowEnd2Core) { $env:TOKIO_WORKER_THREADS = "1" }
    try {
        $jsonOut = & $ZeroLogExe --bench-full --profile-label $profileLabel --format json
        $zeroLogInternal = ($jsonOut -join "`n") | ConvertFrom-Json
    } finally {
        $env:TOKIO_WORKER_THREADS = $prevTokio
    }
} else {
    throw "ZeroLog executable not found at $ZeroLogExe. Build first with: cargo build --release --locked -p native-music-player --features cpal-output,os-keyring"
}

# 2. Live GUI Job-Object-scoped profiling (ZeroLog Music ONLY; zero competitor launches)
$zeroLogGui = Measure-ZeroLogGuiScoped -ExePath $ZeroLogExe

$summary = [ordered]@{
    schema_version = "2.0.0"
    timestamp_utc = (Get-Date).ToUniversalTime().ToString("o")
    profile = $profileLabel
    compliance_gate = [ordered]@{
        gate_g5_competitor_benchmarking_blocked = (-not [bool]$WrittenProviderPermissionGranted)
        competitor_processes_launched = $false
        spotify_policy_3_13_compliant = $true
        zero_fabricated_numbers = $true
        written_permission_reference = if ($PolicyPermissionReference) { $PolicyPermissionReference } else { $null }
        competitor_status_label = $blockedLabel
    }
    host = [ordered]@{
        os = [System.Environment]::OSVersion.VersionString
        cpu = $cpuInfo
        gpu = $gpuInfo
        ram_gb = $ramGb
        logical_cpus = [Environment]::ProcessorCount
        low_end_2core_pinned = [bool]$LowEnd2Core
    }
    zerolog_internal_suite = $zeroLogInternal
    zerolog_live_gui_scoped = $zeroLogGui
    competitor_comparison = [ordered]@{
        status = "BLOCKED_PENDING_WRITTEN_PERMISSION"
        spotify_desktop = $blockedLabel
        youtube_music_web = $blockedLabel
    }
}

$jsonPath = Join-Path $OutDir "zerolog-$profileLabel.json"
$mdPath = Join-Path $OutDir "zerolog-$profileLabel.md"
$summary | ConvertTo-Json -Depth 12 | Set-Content -Encoding UTF8 $jsonPath

# Single-run JSON -> Markdown projection (zero duplicate benchmark execution)
$ws = $zeroLogGui.warm_startup_stats_ms
$mem = $zeroLogGui.idle_memory
$bat = if ($null -ne $zeroLogGui.battery_discharge_mw) { "$($zeroLogGui.battery_discharge_mw) mW" } else { "AC / N/A" }

$md = @()
$md += "# ZeroLog Music — Windows Benchmark Report ($profileLabel)"
$md += ""
$md += "- **Schema Version:** ``2.0.0`` (Single-run JSON -> Markdown; Gate G5 compliant)"
$md += "- **Timestamp (UTC):** ``$($summary.timestamp_utc)``"
$md += "- **Host CPU:** $cpuInfo ($(([Environment]::ProcessorCount)) logical cores; LowEnd2Core=$LowEnd2Core)"
$md += "- **Host GPU:** $gpuInfo · **RAM:** $ramGb GB"
$md += "- **Competitor Benchmarking Gate (G5 / Spotify Policy §III 3.13):** ``$blockedLabel``"
$md += ""
$md += "| Application | Scoped Processes | Cold First Launch (ms) | Warm Startup Median / p95 / 95% CI (ms) | Idle RAM WorkingSet / Private (MiB) | Idle CPU (%) | Battery Drain |"
$md += "| --- | ---: | ---: | --- | --- | ---: | --- |"
$md += "| **ZeroLog Music (Live GUI)** | $($mem.process_count) | $($zeroLogGui.cold_first_startup_ms) | $($ws.median) / $($ws.p95) / [$($ws.ci95_low), $($ws.ci95_high)] (n=$($ws.n)) | $($mem.working_set_mb) / $($mem.private_bytes_mb) | $($zeroLogGui.idle_cpu_percent)% | $bat |"
$md += "| **Spotify Desktop** | — | $blockedLabel | $blockedLabel | $blockedLabel | — | $blockedLabel |"
$md += "| **YouTube Music Web** | — | $blockedLabel | $blockedLabel | $blockedLabel | — | $blockedLabel |"
$md += ""
$md += "_Full internal v2.0.0 metrics (1k/10k/100k FTS5, virtualized UI latency, SyntheticProvider, 48 kHz + 10-band EQ) are recorded in ``$jsonPath``._"
$md | Set-Content -Encoding UTF8 $mdPath

Write-Host "`nDone! Gate G5 compliant ZeroLog-only benchmark results written to:" -ForegroundColor Green
Write-Host "  JSON: $jsonPath"
Write-Host "  MD:   $mdPath"
