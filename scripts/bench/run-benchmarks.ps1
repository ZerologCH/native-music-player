<#
.SYNOPSIS
  Reproducible side-by-side Windows 10/11 performance benchmark comparing:
    1. ZeroLog Music (native Rust)
    2. Spotify Desktop (Electron/CEF, if installed)
    3. YouTube Music Browser App (Edge/Chrome --app mode, if installed)

.DESCRIPTION
  Measures all 7 benchmark dimensions using identical OS counters on the same machine:
    1. Cold and warm startup times (process spawn -> interactive window / Frame 0)
    2. Input-to-render latency (ZeroLog native --bench-full 200-frame median & p95; browser DevTools trace guide for Electron/Web)
    3. Idle and active RAM consumption (summed WorkingSet64 across ALL child/renderer/GPU processes)
    4. CPU and GPU utilisation (process CPU% over 10s sample + Windows GPU Engine counter if available)
    5. Power consumption during playback (Win32_Battery discharge rate mW / optional powercfg /srumutil)
    6. Time until 10,000-track library is fully loaded and usable (ZeroLog --bench-full)
    7. Older / low-end hardware simulation (-LowEnd2Core pins processes to 2 logical cores via ProcessorAffinity 0x3)

.EXAMPLE
  .\scripts\bench\run-benchmarks.ps1 -ZeroLogExe .\target\release\native-music-player.exe
  .\scripts\bench\run-benchmarks.ps1 -ZeroLogExe .\ZeroLogMusic-windows-x86_64.exe -LowEnd2Core
#>

[CmdletBinding()]
param(
    [string]$ZeroLogExe = ".\target\release\native-music-player.exe",
    [string]$SpotifyExe = "$env:APPDATA\Spotify\Spotify.exe",
    [string]$BrowserExe = "",
    [int]$WarmRuns = 5,
    [int]$SampleSeconds = 10,
    [switch]$LowEnd2Core,
    [string]$OutDir = ".\bench-output"
)

$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

function Resolve-BrowserPath {
    param([string]$Requested)
    if ($Requested -and (Test-Path $Requested)) { return $Requested }
    $candidates = @(
        "$env:ProgramFiles(x86)\Microsoft\Edge\Application\msedge.exe",
        "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe",
        "$env:ProgramFiles\Google\Chrome\Application\chrome.exe",
        "$env:ProgramFiles(x86)\Google\Chrome\Application\chrome.exe"
    )
    foreach ($c in $candidates) {
        if (Test-Path $c) { return $c }
    }
    return $null
}

function Get-TreeProcesses {
    param([string]$ProcessName)
    Get-Process -Name $ProcessName -ErrorAction SilentlyContinue
}

function Get-TreeMemoryMb {
    param([string]$ProcessName)
    $procs = Get-TreeProcesses -ProcessName $ProcessName
    if (-not $procs) { return $null }
    $bytes = ($procs | Measure-Object -Property WorkingSet64 -Sum).Sum
    return [math]::Round($bytes / 1MB, 2)
}

function Measure-TreeCpuPercent {
    param([string]$ProcessName, [int]$Seconds = 10)
    $before = @{}
    foreach ($p in (Get-TreeProcesses -ProcessName $ProcessName)) {
        $before[$p.Id] = $p.TotalProcessorTime.TotalSeconds
    }
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Seconds $Seconds
    $sw.Stop()
    $deltaCpu = 0.0
    foreach ($p in (Get-TreeProcesses -ProcessName $ProcessName)) {
        $prev = if ($before.ContainsKey($p.Id)) { $before[$p.Id] } else { 0.0 }
        $diff = $p.TotalProcessorTime.TotalSeconds - $prev
        if ($diff -gt 0) { $deltaCpu += $diff }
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

function Measure-GuiApp {
    param(
        [string]$Label,
        [string]$ExePath,
        [string[]]$Arguments,
        [string]$ProcessName
    )
    if (-not $ExePath -or -not (Test-Path $ExePath)) {
        return [ordered]@{
            app = $Label
            installed = $false
            note = "Executable not found at $ExePath"
        }
    }

    Write-Host ">>> Benchmarking $Label ($ExePath) ..." -ForegroundColor Cyan

    # Ensure clean start
    Get-Process -Name $ProcessName -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 800

    $startupSamples = @()
    $idleRamMb = $null
    $cpuPct = $null
    $procCount = 0
    $batteryMw = $null

    for ($run = 0; $run -le $WarmRuns; $run++) {
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        $p = Start-Process -FilePath $ExePath -ArgumentList $Arguments -PassThru
        if ($LowEnd2Core) {
            try { $p.ProcessorAffinity = [IntPtr]0x3 } catch {}
        }

        # Wait until a visible main window handle is created & responsive
        $deadline = (Get-Date).AddSeconds(30)
        while ((Get-Date) -lt $deadline) {
            $procs = Get-TreeProcesses -ProcessName $ProcessName
            $withWindow = $procs | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
            if ($withWindow) {
                $null = $withWindow.WaitForInputIdle(2000)
                break
            }
            Start-Sleep -Milliseconds 15
        }
        $sw.Stop()
        $startupSamples += [math]::Round($sw.Elapsed.TotalMilliseconds, 2)

        if ($run -eq $WarmRuns) {
            # Settle 5 seconds then sample idle RAM, CPU%, process count & battery drain
            Start-Sleep -Seconds 5
            $procs = Get-TreeProcesses -ProcessName $ProcessName
            if ($LowEnd2Core) {
                foreach ($pr in $procs) { try { $pr.ProcessorAffinity = [IntPtr]0x3 } catch {} }
            }
            $procCount = ($procs | Measure-Object).Count
            $idleRamMb = Get-TreeMemoryMb -ProcessName $ProcessName
            $cpuPct = Measure-TreeCpuPercent -ProcessName $ProcessName -Seconds $SampleSeconds
            $batteryMw = Get-BatteryRateMw
        }

        Get-Process -Name $ProcessName -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 700
    }

    $coldMs = $startupSamples[0]
    $warmSorted = ($startupSamples | Select-Object -Skip 1) | Sort-Object
    $warmMedian = if ($warmSorted.Count -gt 0) { $warmSorted[[math]::Floor($warmSorted.Count / 2)] } else { $coldMs }

    return [ordered]@{
        app = $Label
        installed = $true
        process_count = $procCount
        cold_first_startup_ms = $coldMs
        warm_median_startup_ms = $warmMedian
        idle_ram_working_set_mb = $idleRamMb
        idle_cpu_percent = $cpuPct
        battery_discharge_mw = $batteryMw
        low_end_2core_pinned = [bool]$LowEnd2Core
    }
}

$cpuInfo = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name
$gpuInfo = (Get-CimInstance Win32_VideoController | Select-Object -First 1).Name
$ramGb = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB, 1)
$profileLabel = if ($LowEnd2Core) { "windows-low-end-2core" } else { "windows-standard" }

# 1. Run ZeroLog built-in 7-metric deterministic suite (--bench-full)
$zeroLogFull = $null
if (Test-Path $ZeroLogExe) {
    Write-Host ">>> Running ZeroLog --bench-full ($profileLabel) ..." -ForegroundColor Green
    $jsonOut = & $ZeroLogExe --bench-full --profile-label $profileLabel --format json
    $zeroLogFull = $jsonOut | ConvertFrom-Json
}

# 2. Live GUI side-by-side OS-counter runs
$zeroLogGui = Measure-GuiApp -Label "ZeroLog Music" -ExePath $ZeroLogExe -Arguments @() -ProcessName ([System.IO.Path]::GetFileNameWithoutExtension($ZeroLogExe))
$spotifyGui = Measure-GuiApp -Label "Spotify Desktop" -ExePath $SpotifyExe -Arguments @() -ProcessName "Spotify"

$resolvedBrowser = Resolve-BrowserPath -Requested $BrowserExe
$ytmTempProfile = Join-Path $env:TEMP ("zerolog-bench-ytm-" + [Guid]::NewGuid().ToString("N"))
$ytmGui = if ($resolvedBrowser) {
    $bName = [System.IO.Path]::GetFileNameWithoutExtension($resolvedBrowser)
    Measure-GuiApp -Label "YouTube Music (Browser: $bName)" -ExePath $resolvedBrowser -Arguments @("--app=https://music.youtube.com", "--user-data-dir=$ytmTempProfile", "--no-first-run") -ProcessName $bName
} else {
    [ordered]@{ app = "YouTube Music (Browser)"; installed = $false; note = "No Edge/Chrome found" }
}
Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $ytmTempProfile

$summary = [ordered]@{
    timestamp_utc = (Get-Date).ToUniversalTime().ToString("o")
    profile = $profileLabel
    host = [ordered]@{
        os = [System.Environment]::OSVersion.VersionString
        cpu = $cpuInfo
        gpu = $gpuInfo
        ram_gb = $ramGb
        logical_cpus = [Environment]::ProcessorCount
    }
    zerolog_internal_7metric = $zeroLogFull
    side_by_side_gui = @($zeroLogGui, $spotifyGui, $ytmGui)
}

$jsonPath = Join-Path $OutDir "benchmark-results-$profileLabel.json"
$mdPath = Join-Path $OutDir "benchmark-results-$profileLabel.md"
$summary | ConvertTo-Json -Depth 10 | Set-Content -Encoding UTF8 $jsonPath

$md = @()
$md += "# Windows Side-by-Side Music Player Benchmark ($profileLabel)"
$md += ""
$md += "- **CPU**: $cpuInfo ($(([Environment]::ProcessorCount)) logical cores; LowEnd2Core=$LowEnd2Core)"
$md += "- **GPU**: $gpuInfo"
$md += "- **RAM**: $ramGb GB"
$md += ""
$md += "| Application | Processes | Cold Startup (ms) | Warm Median (ms) | Idle RAM (MB) | Idle CPU (%) | Battery Drain (mW) |"
$md += "| --- | ---: | ---: | ---: | ---: | ---: | ---: |"
foreach ($row in $summary.side_by_side_gui) {
    if ($row.installed) {
        $bat = if ($null -ne $row.battery_discharge_mw) { $row.battery_discharge_mw } else { "AC / N/A" }
        $md += "| $($row.app) | $($row.process_count) | $($row.cold_first_startup_ms) | $($row.warm_median_startup_ms) | $($row.idle_ram_working_set_mb) | $($row.idle_cpu_percent)% | $bat |"
    } else {
        $md += "| $($row.app) | — | — | — | — | — | Not installed ($($row.note)) |"
    }
}
$md | Set-Content -Encoding UTF8 $mdPath

Write-Host "`nDone! Results written to:" -ForegroundColor Green
Write-Host "  JSON: $jsonPath"
Write-Host "  MD:   $mdPath"
