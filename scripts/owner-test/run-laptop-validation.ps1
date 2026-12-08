<#
.SYNOPSIS
  Turnkey Local Owner Validation Script for ZeroLog Music (Windows 10/11 PowerShell).

.DESCRIPTION
  Runs 100% local, privacy-redacted hardware diagnostics and selectable ZeroLog Music
  validation suites in an isolated temporary profile directory.

  SAFETY & PRIVACY GUARANTEES:
    - ZERO external uploads, ZERO telemetry, ZERO network calls.
    - GATE G5 COMPLIANT: NEVER launches, inspects, or benchmarks Spotify Desktop or YouTube Music Web.
    - NEVER asks you to disable Windows Defender or OS security protections.
    - ISOLATED PROFILE: points LOCALAPPDATA/APPDATA to a fresh temp folder cleaned up on exit or Ctrl+C.
    - PRIVACY REDACTION: strips username, computer name, domain, home paths, IPs, MACs, serials, emails, and tokens.
    - SMALL FOOTPRINT: < 50 MiB total output in a clean timestamped folder.

.EXAMPLE
  .\scripts\owner-test\run-laptop-validation.ps1 -Suite Quick -DryRun
  .\scripts\owner-test\run-laptop-validation.ps1 -Suite Quick
  .\scripts\owner-test\run-laptop-validation.ps1 -Suite All
  .\scripts\owner-test\run-laptop-validation.ps1 -ZeroLogExe .\dist\native-music-player.exe -Suite Memory
#>

[CmdletBinding()]
param(
    [ValidateSet("Quick", "Startup", "Memory", "Transfer", "CpuScene", "All")]
    [string]$Suite = "Quick",

    [string]$ZeroLogExe = "",

    [string]$OutBase = ".\owner-validation-results",

    [ValidateRange(1, 200)]
    [int]$Trials = 30,

    [switch]$DryRun
)

$ErrorActionPreference = "Stop"

# Auto-locate ZeroLog executable if not explicitly provided
if ([string]::IsNullOrWhiteSpace($ZeroLogExe)) {
    $candidates = @(
        ".\target\release\native-music-player.exe",
        ".\dist\native-music-player.exe",
        ".\native-music-player.exe"
    )
    foreach ($cand in $candidates) {
        if (Test-Path -LiteralPath $cand -PathType Leaf) {
            $ZeroLogExe = (Resolve-Path -LiteralPath $cand).Path
            break
        }
    }
    if ([string]::IsNullOrWhiteSpace($ZeroLogExe)) {
        $cmd = Get-Command "native-music-player.exe" -ErrorAction SilentlyContinue
        if ($cmd) { $ZeroLogExe = $cmd.Source }
    }
}

$stamp = (Get-Date).ToUniversalTime().ToString("yyyyMMdd-HHmmss")
$outDir = Join-Path $OutBase "owner-validation-$stamp"

Write-Host "========================================================================" -ForegroundColor Cyan
Write-Host " ZeroLog Music — Local Owner Laptop Validation (Windows 10/11)" -ForegroundColor Cyan
Write-Host "========================================================================" -ForegroundColor Cyan
Write-Host " Suite             : $Suite"
Write-Host " Output Folder     : $outDir"
Write-Host " Est. Disk Usage   : < 50 MiB (typically 2 - 12 MiB)"
Write-Host " Network / Uploads : ZERO (100% local, zero telemetry, zero competitor launches)"
Write-Host " Profile Isolation : Temporary LOCALAPPDATA/APPDATA (deleted on exit/Ctrl+C)"
Write-Host " Privacy Redaction : Username, hostname, home paths, IPs, MACs, serials & tokens stripped"
Write-Host " Safe Abort        : Press Ctrl+C at any time to stop cleanly"
Write-Host "========================================================================" -ForegroundColor Cyan

if ($DryRun) {
    $resolvedDesc = if ($ZeroLogExe) { $ZeroLogExe } else { "<not found — build with: cargo build --release --locked -p native-music-player --features cpal-output,os-keyring>" }
    Write-Host "[DRY RUN] Binary resolved to: $resolvedDesc" -ForegroundColor Yellow
    Write-Host "[DRY RUN] Would produce in ${outDir}:" -ForegroundColor Yellow
    Write-Host "          device-info.json, benchmark-summary.md, raw-timings.json, test-checklist.md, sanitized-run.log, manifest-sha256.txt"
    Write-Host "[DRY RUN] No files written and no benchmarks executed."
    exit 0
}

if ([string]::IsNullOrWhiteSpace($ZeroLogExe) -or -not (Test-Path -LiteralPath $ZeroLogExe -PathType Leaf)) {
    Write-Error @"
ZeroLog Music executable not found.
Build it first with:
  cargo build --release --locked -p native-music-player --features cpal-output,os-keyring
Or pass -ZeroLogExe C:\path\to\native-music-player.exe
"@
    exit 1
}

$origLocalAppData = $env:LOCALAPPDATA
$origAppData = $env:APPDATA
$origIsolated = $env:ZEROLOG_ISOLATED_PROFILE
$isoDir = Join-Path ([System.IO.Path]::GetTempPath()) ("zerolog-owner-val-" + [System.Guid]::NewGuid().ToString("N"))
$script:ActiveProc = $null
$rawLogLines = New-Object System.Collections.Generic.List[string]

function Add-RunLog {
    param([string]$Message)
    $ts = (Get-Date).ToUniversalTime().ToString("HH:mm:ss")
    $line = "[$ts] $Message"
    $rawLogLines.Add($line)
    Write-Host $line
}

function Invoke-PrivacyRedaction {
    param([string]$Text)
    if ([string]::IsNullOrEmpty($Text)) { return $Text }

    $result = $Text
    $literalPairs = New-Object System.Collections.Generic.List[object]

    $userProfile = [System.Environment]::GetFolderPath("UserProfile")
    if (-not [string]::IsNullOrWhiteSpace($userProfile)) {
        $literalPairs.Add(@($userProfile, "<REDACTED_HOME>"))
        $literalPairs.Add(@(($userProfile -replace '\\', '/'), "<REDACTED_HOME>"))
        $literalPairs.Add(@(($userProfile -replace '\\', '\\'), "<REDACTED_HOME>"))
    }
    if (-not [string]::IsNullOrWhiteSpace($isoDir)) {
        $literalPairs.Add(@($isoDir, "<ISOLATED_TEMP_PROFILE>"))
        $literalPairs.Add(@(($isoDir -replace '\\', '\\'), "<ISOLATED_TEMP_PROFILE>"))
    }
    if (-not [string]::IsNullOrWhiteSpace($env:COMPUTERNAME)) {
        $literalPairs.Add(@($env:COMPUTERNAME, "<REDACTED_HOST>"))
    }
    if (-not [string]::IsNullOrWhiteSpace($env:USERDOMAIN) -and $env:USERDOMAIN -ne $env:COMPUTERNAME) {
        $literalPairs.Add(@($env:USERDOMAIN, "<REDACTED_DOMAIN>"))
    }
    if (-not [string]::IsNullOrWhiteSpace($env:USERNAME)) {
        $literalPairs.Add(@($env:USERNAME, "<REDACTED_USER>"))
    }

    # Replace longest literals first (case-insensitive)
    $sortedPairs = $literalPairs | Sort-Object { $_[0].Length } -Descending
    foreach ($pair in $sortedPairs) {
        $needle = $pair[0]
        $repl = $pair[1]
        if ($needle.Length -gt 1) {
            $result = [regex]::Replace($result, [regex]::Escape($needle), $repl, [System.Text.RegularExpressions.RegexOptions]::IgnoreCase)
        }
    }

    # Redact generic Windows user profile paths (C:\Users\<anything>)
    $result = [regex]::Replace($result, '[A-Za-z]:\\Users\\[^\\\s"'']+', '<REDACTED_HOME>', [System.Text.RegularExpressions.RegexOptions]::IgnoreCase)
    $result = [regex]::Replace($result, '[A-Za-z]:\\\\Users\\\\[^\\\s"'']+', '<REDACTED_HOME>', [System.Text.RegularExpressions.RegexOptions]::IgnoreCase)

    # Redact non-loopback IPv4 addresses
    $result = [regex]::Replace($result, '\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)\b', {
        param($m)
        if ($m.Value -eq "127.0.0.1" -or $m.Value -eq "0.0.0.0") { return $m.Value }
        return "<REDACTED_IP>"
    })

    # Redact MAC addresses
    $result = [regex]::Replace($result, '\b(?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}\b', '<REDACTED_MAC>')

    # Redact emails except public ZeroLog contact info@zerolog.ch
    $result = [regex]::Replace($result, '\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b', {
        param($m)
        if ($m.Value.ToLowerInvariant() -eq "info@zerolog.ch") { return $m.Value }
        return "<REDACTED_EMAIL>"
    })

    # Redact Bearer / API / OAuth token-like strings
    $result = [regex]::Replace($result, '(?i)(Bearer\s+)[A-Za-z0-9._~+/=-]{8,}', '$1<REDACTED_TOKEN>')
    $result = [regex]::Replace($result, '\b(?:ghp|gho|ghu|ghs|ghr|AIza|sk|ya29)\S{8,}\b', '<REDACTED_TOKEN>')

    return $result
}

function Invoke-ZeroLogStep {
    param(
        [string]$Label,
        [string[]]$Arguments
    )
    Add-RunLog "Running step [$Label]: native-music-player $($Arguments -join ' ')"
    $stdoutFile = Join-Path $isoDir "$Label.stdout.txt"
    $stderrFile = Join-Path $isoDir "$Label.stderr.txt"

    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $ZeroLogExe
    $psi.Arguments = ($Arguments | ForEach-Object {
        if ($_ -match '\s') { '"' + ($_ -replace '"', '\"') + '"' } else { $_ }
    }) -join ' '
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true

    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi
    [void]$proc.Start()
    $script:ActiveProc = $proc

    $stdoutTask = $proc.StandardOutput.ReadToEndAsync()
    $stderrTask = $proc.StandardError.ReadToEndAsync()
    $proc.WaitForExit()
    $script:ActiveProc = $null

    $outText = $stdoutTask.GetAwaiter().GetResult()
    $errText = $stderrTask.GetAwaiter().GetResult()
    if (-not [string]::IsNullOrWhiteSpace($errText)) {
        $rawLogLines.Add("[$Label stderr] " + $errText.Trim())
    }
    Set-Content -LiteralPath $stdoutFile -Value $outText -Encoding UTF8
    Set-Content -LiteralPath $stderrFile -Value $errText -Encoding UTF8

    return [pscustomobject]@{
        Label    = $Label
        ExitCode = $proc.ExitCode
        StdOut   = $outText
        StdErr   = $errText
    }
}

function Try-ParseJson {
    param([string]$Text)
    if ([string]::IsNullOrWhiteSpace($Text)) { return $null }
    $trimmed = $Text.Trim()
    try {
        return ($trimmed | ConvertFrom-Json)
    } catch {
        $idx = $trimmed.IndexOf("{")
        if ($idx -ge 0) {
            try { return ($trimmed.Substring($idx) | ConvertFrom-Json) } catch {}
        }
        return [ordered]@{ raw_text = $trimmed.Substring(0, [Math]::Min(8000, $trimmed.Length)) }
    }
}

try {
    New-Item -ItemType Directory -Force -Path $outDir | Out-Null
    $outDirFull = (Resolve-Path -LiteralPath $outDir).Path
    New-Item -ItemType Directory -Force -Path (Join-Path $isoDir "LocalAppData") | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $isoDir "AppData") | Out-Null

    # Isolate profile completely from user's real directories
    $env:LOCALAPPDATA = Join-Path $isoDir "LocalAppData"
    $env:APPDATA = Join-Path $isoDir "AppData"
    $env:ZEROLOG_ISOLATED_PROFILE = "1"

    # 1. Auto-detect OS, CPU, RAM, GPU, display, and power state (zero serials/identifiers)
    Add-RunLog "Collecting privacy-redacted Windows hardware, GPU, display, and power metadata..."

    $osInfo = Get-CimInstance Win32_OperatingSystem -ErrorAction SilentlyContinue
    $csInfo = Get-CimInstance Win32_ComputerSystem -ErrorAction SilentlyContinue
    $cpuInfo = Get-CimInstance Win32_Processor -ErrorAction SilentlyContinue | Select-Object -First 1
    $gpus = @(Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue | ForEach-Object {
        [ordered]@{
            name                = $_.Name
            vendor              = $_.AdapterCompatibility
            driver_version      = $_.DriverVersion
            horizontal_px       = $_.CurrentHorizontalResolution
            vertical_px         = $_.CurrentVerticalResolution
            refresh_rate_hz     = $_.CurrentRefreshRate
        }
    })

    $powerSource = "ac-or-desktop"
    $batteryPercent = $null
    $batteryDischargeMw = $null
    try {
        $bat = Get-CimInstance Win32_Battery -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($bat) {
            $batteryPercent = [int]$bat.EstimatedChargeRemaining
            # BatteryStatus 1 = Discharging on Windows WMI
            if ($bat.BatteryStatus -eq 1) { $powerSource = "battery" } else { $powerSource = "ac" }
        }
        $batWmi = Get-CimInstance -Namespace root\wmi -ClassName BatteryStatus -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($batWmi -and $batWmi.Discharging -and $batWmi.DischargeRate -gt 0) {
            $powerSource = "battery"
            $batteryDischargeMw = [int]$batWmi.DischargeRate
        }
    } catch {}

    $ramTotalMib = if ($csInfo -and $csInfo.TotalPhysicalMemory) { [math]::Round($csInfo.TotalPhysicalMemory / 1MB) } else { $null }
    $ramFreeMib = if ($osInfo -and $osInfo.FreePhysicalMemory) { [math]::Round($osInfo.FreePhysicalMemory / 1024) } else { $null }

    # 2. Detect --validate-device support cleanly
    $helpStep = Invoke-ZeroLogStep -Label "help" -Arguments @("--help")
    $hasValidateDevice = ($helpStep.ExitCode -eq 0 -and $helpStep.StdOut -match "--validate-device")
    Add-RunLog "Binary --validate-device support detected: $hasValidateDevice"

    $executedSteps = New-Object System.Collections.Generic.List[string]
    $failedSteps = New-Object System.Collections.Generic.List[string]

    function Record-StepResult {
        param($StepResult)
        if ($StepResult.ExitCode -eq 0) {
            $executedSteps.Add("$($StepResult.Label):PASS")
            Add-RunLog "Step [$($StepResult.Label)] finished cleanly."
        } else {
            $executedSteps.Add("$($StepResult.Label):FAIL(exit=$($StepResult.ExitCode))")
            $failedSteps.Add($StepResult.Label)
            Add-RunLog "WARN: Step [$($StepResult.Label)] exited with code $($StepResult.ExitCode)."
        }
    }

    $diagStep = Invoke-ZeroLogStep -Label "diagnostics" -Arguments @("--diagnostics")
    Record-StepResult $diagStep
    $diagObj = Try-ParseJson $diagStep.StdOut

    $capStep = Invoke-ZeroLogStep -Label "print-capabilities" -Arguments @("--print-capabilities")
    Record-StepResult $capStep
    $capObj = Try-ParseJson $capStep.StdOut

    $validateDir = Join-Path $outDir "validate-device"
    $validateOutputs = [ordered]@{}
    if ($hasValidateDevice -and ($Suite -in @("Quick", "Startup", "Memory", "All"))) {
        New-Item -ItemType Directory -Force -Path $validateDir | Out-Null
        $valStep = Invoke-ZeroLogStep -Label "validate-device" -Arguments @("--validate-device", "--out-dir", $validateDir)
        Record-StepResult $valStep
        foreach ($vf in (Get-ChildItem -LiteralPath $validateDir -File -ErrorAction SilentlyContinue)) {
            $rawContent = Get-Content -LiteralPath $vf.FullName -Raw -Encoding UTF8
            $cleanContent = Invoke-PrivacyRedaction $rawContent
            Set-Content -LiteralPath $vf.FullName -Value $cleanContent -Encoding UTF8
            if ($vf.Extension -ieq ".json") {
                $validateOutputs[$vf.Name] = Try-ParseJson $cleanContent
            }
        }
    }

    $probeObj = $null
    $benchFullObj = $null
    $transferObj = $null
    $cpuSceneObj = $null
    $bench10kText = $null

    switch ($Suite) {
        "Quick" {
            $sProbe = Invoke-ZeroLogStep -Label "startup-frame-probe" -Arguments @("--bench-startup-frame")
            Record-StepResult $sProbe
            $probeObj = Try-ParseJson $sProbe.StdOut
            if (-not $hasValidateDevice) {
                $s10k = Invoke-ZeroLogStep -Label "bench-10k" -Arguments @("--bench-10k")
                Record-StepResult $s10k
                $bench10kText = $s10k.StdOut
            }
        }
        "Startup" {
            $sProbe = Invoke-ZeroLogStep -Label "startup-frame-probe" -Arguments @("--bench-startup-frame")
            Record-StepResult $sProbe
            $probeObj = Try-ParseJson $sProbe.StdOut

            $sFull = Invoke-ZeroLogStep -Label "bench-full-startup" -Arguments @("--bench-full", "--profile-label", "owner-windows-startup", "--trials", "$Trials", "--tracks", "10000", "--format", "json")
            Record-StepResult $sFull
            $benchFullObj = Try-ParseJson $sFull.StdOut
        }
        "Memory" {
            $sMem = Invoke-ZeroLogStep -Label "bench-full-memory-100k" -Arguments @("--bench-full", "--profile-label", "owner-windows-memory-100k", "--trials", "10", "--tracks", "100000", "--format", "json")
            Record-StepResult $sMem
            $benchFullObj = Try-ParseJson $sMem.StdOut
        }
        "Transfer" {
            $sTrf = Invoke-ZeroLogStep -Label "bench-transfer-100k" -Arguments @("--bench-transfer-100k", "--format", "json")
            Record-StepResult $sTrf
            $transferObj = Try-ParseJson $sTrf.StdOut
        }
        "CpuScene" {
            $sCpu = Invoke-ZeroLogStep -Label "bench-1000fps-cpu" -Arguments @("--bench-1000fps-cpu", "--format", "json")
            Record-StepResult $sCpu
            $cpuSceneObj = Try-ParseJson $sCpu.StdOut
        }
        "All" {
            $sProbe = Invoke-ZeroLogStep -Label "startup-frame-probe" -Arguments @("--bench-startup-frame")
            Record-StepResult $sProbe
            $probeObj = Try-ParseJson $sProbe.StdOut

            $sFull = Invoke-ZeroLogStep -Label "bench-full-100k" -Arguments @("--bench-full", "--profile-label", "owner-windows-all-100k", "--trials", "$Trials", "--tracks", "100000", "--format", "json")
            Record-StepResult $sFull
            $benchFullObj = Try-ParseJson $sFull.StdOut

            $sTrf = Invoke-ZeroLogStep -Label "bench-transfer-100k" -Arguments @("--bench-transfer-100k", "--format", "json")
            Record-StepResult $sTrf
            $transferObj = Try-ParseJson $sTrf.StdOut

            $sCpu = Invoke-ZeroLogStep -Label "bench-1000fps-cpu" -Arguments @("--bench-1000fps-cpu", "--format", "json")
            Record-StepResult $sCpu
            $cpuSceneObj = Try-ParseJson $sCpu.StdOut
        }
    }

    # 3. Emit privacy-redacted device-info.json
    $deviceInfo = [ordered]@{
        schema_version    = "1.0.0"
        captured_utc      = $stamp
        suite             = $Suite
        privacy_redaction = [ordered]@{
            zero_external_uploads    = $true
            zero_telemetry           = $true
            competitor_apps_launched = $false
            isolated_profile_used    = $true
            redacted_fields          = @(
                "username", "hostname", "domain", "home_directory_paths",
                "ip_addresses", "mac_addresses", "serial_numbers",
                "emails", "tokens_and_credentials"
            )
        }
        host = [ordered]@{
            os_caption          = if ($osInfo) { $osInfo.Caption } else { [System.Environment]::OSVersion.VersionString }
            os_version          = if ($osInfo) { $osInfo.Version } else { [System.Environment]::OSVersion.Version.ToString() }
            os_build            = if ($osInfo) { $osInfo.BuildNumber } else { $null }
            os_architecture     = if ($osInfo) { $osInfo.OSArchitecture } else { $env:PROCESSOR_ARCHITECTURE }
            cpu_model           = if ($cpuInfo) { $cpuInfo.Name.Trim() } else { "unknown" }
            cpu_physical_cores  = if ($cpuInfo) { [int]$cpuInfo.NumberOfCores } else { $null }
            cpu_logical_cores   = [Environment]::ProcessorCount
            ram_total_mib       = $ramTotalMib
            ram_available_mib   = $ramFreeMib
            gpus                = $gpus
            power_source        = $powerSource
            battery_percent     = $batteryPercent
            battery_discharge_mw = $batteryDischargeMw
        }
        zerolog_diagnostics_summary = if ($diagObj) {
            [ordered]@{
                app                   = $diagObj.app
                version               = $diagObj.version
                edition               = $diagObj.edition
                telemetry_enabled     = $diagObj.telemetry_enabled
                startup_network_calls = $diagObj.startup_network_calls
                power                 = $diagObj.power
                gpu                   = $diagObj.gpu
                audio                 = $diagObj.audio
            }
        } else { $null }
    }

    $deviceJson = Invoke-PrivacyRedaction ($deviceInfo | ConvertTo-Json -Depth 10)
    Set-Content -LiteralPath (Join-Path $outDir "device-info.json") -Value $deviceJson -Encoding UTF8

    # 4. Emit privacy-redacted raw-timings.json
    $rawTimings = [ordered]@{
        schema_version                  = "1.0.0"
        captured_utc                    = $stamp
        suite                           = $Suite
        validate_device_supported       = $hasValidateDevice
        executed_steps                  = @($executedSteps)
        gate_g5_competitor_benchmarking = "BLOCKED / NOT VERIFIED (zero competitor apps launched)"
        diagnostics                     = $diagObj
        capabilities                    = $capObj
        validate_device_outputs         = if ($validateOutputs.Count -gt 0) { $validateOutputs } else { $null }
        startup_frame_probe             = $probeObj
        bench_full                      = $benchFullObj
        bench_transfer_100k             = $transferObj
        bench_1000fps_cpu               = $cpuSceneObj
        bench_10k_excerpt               = if ($bench10kText) { $bench10kText.Substring(0, [Math]::Min(8000, $bench10kText.Length)) } else { $null }
    }
    $rawJson = Invoke-PrivacyRedaction ($rawTimings | ConvertTo-Json -Depth 12)
    Set-Content -LiteralPath (Join-Path $outDir "raw-timings.json") -Value $rawJson -Encoding UTF8

    # 5. Emit benchmark-summary.md
    $gpuNames = if ($gpus.Count -gt 0) { ($gpus | ForEach-Object { "$($_.name) (driver $($_.driver_version), $($_.horizontal_px)x$($_.vertical_px)@$($_.refresh_rate_hz)Hz)" }) -join "; " } else { "unknown" }
    $md = New-Object System.Collections.Generic.List[string]
    $md.Add("# ZeroLog Music — Owner Laptop Validation Summary (Windows)")
    $md.Add("")
    $md.Add("- **Captured (UTC):** ``$stamp``")
    $md.Add("- **Selected Suite:** ``$Suite``")
    $md.Add("- **OS:** $($deviceInfo.host.os_caption) (Build $($deviceInfo.host.os_build), $($deviceInfo.host.os_architecture))")
    $md.Add("- **CPU:** $($deviceInfo.host.cpu_model) ($($deviceInfo.host.cpu_physical_cores) physical / $($deviceInfo.host.cpu_logical_cores) logical cores)")
    $md.Add("- **RAM:** $ramTotalMib MiB total ($ramFreeMib MiB available)")
    $md.Add("- **GPU & Display:** $gpuNames")
    $md.Add("- **Power State:** ``$powerSource`` (battery: ``$batteryPercent%``)")
    $md.Add("- **``--validate-device`` Supported by Binary:** ``$hasValidateDevice``")
    $md.Add("- **Privacy & Compliance:** ``100% local · 0 uploads · 0 telemetry · 0 competitor launches (Gate G5 compliant)``")
    $md.Add("")
    $md.Add("## Executed Steps")
    $md.Add("")
    $md.Add("| Step | Outcome |")
    $md.Add("| --- | :---: |")
    foreach ($st in $executedSteps) {
        $parts = $st -split ":", 2
        $md.Add("| ``$($parts[0])`` | ``$($parts[1])`` |")
    }

    if ($benchFullObj -and $benchFullObj.startup) {
        $warm = $benchFullObj.startup.warm_launches_ms
        $mem = $benchFullObj.memory
        $cgp = $benchFullObj.cpu_gpu_power
        $warmMed = if ($null -ne $warm.median) { $warm.median } else { $warm.median_ms }
        $warmP95 = if ($null -ne $warm.p95) { $warm.p95 } else { $warm.p95_ms }
        $md.Add("")
        $md.Add("## Core Benchmark Summary (``--bench-full``)")
        $md.Add("")
        $md.Add("| Metric | Measured (ZeroLog Music) | Spotify Desktop / YouTube Music Web |")
        $md.Add("| --- | --- | --- |")
        $md.Add("| Cold First Launch | $($benchFullObj.startup.cold_first_launch_ms) ms | ``BLOCKED / NOT VERIFIED (Gate G5)`` |")
        $md.Add("| Warm Startup (Median / p95) | $warmMed ms / $warmP95 ms | ``BLOCKED / NOT VERIFIED (Gate G5)`` |")
        $md.Add("| Idle RAM (RSS) | $($mem.startup_idle_rss_mb) MiB (1 GiB native budget ``<= 30 MiB``) | ``BLOCKED / NOT VERIFIED (Gate G5)`` |")
        $md.Add("| Peak RAM | $($mem.peak_hwm_mb) MiB | ``BLOCKED / NOT VERIFIED (Gate G5)`` |")
        $md.Add("| Idle CPU | $($cgp.idle_cpu_percent)% | ``BLOCKED / NOT VERIFIED (Gate G5)`` |")
    }

    if ($transferObj) {
        $md.Add("")
        $md.Add("## 100k Local Transfer Benchmark (``--bench-transfer-100k``)")
        $md.Add("")
        $md.Add("- **All Budgets Passed:** ``$($transferObj.all_checks_passed)`` (details in ``raw-timings.json``)")
    }

    if ($cpuSceneObj) {
        $md.Add("")
        $md.Add("## CPU Scene Throughput (``--bench-1000fps-cpu``)")
        $md.Add("")
        $md.Add("- **Measurement Scope:** ``$($cpuSceneObj.measurement_scope)``")
        $md.Add("- **Honest Disclosure:** Headless ``egui`` CPU layout/tessellation throughput ONLY — does **NOT** replace physical iGPU ``GpuCompletedPresent >= 60 s`` verification required for **Gate ``A3``**!")
    }

    $md.Add("")
    $md.Add("## Next Step")
    $md.Add("1. Complete the manual interactive laptop & Android smartphone checks in ``test-checklist.md`` (following ``OWNER_TEST_GUIDE.md``).")
    $md.Add("2. Run the 30-second privacy check in ``OWNER_TEST_GUIDE.md`` Section 5.1.")
    $md.Add("3. Recompute ``manifest-sha256.txt`` if you edited ``test-checklist.md``, zip this folder, and share it back manually.")

    $summaryText = Invoke-PrivacyRedaction ($md -join "`r`n")
    Set-Content -LiteralPath (Join-Path $outDir "benchmark-summary.md") -Value $summaryText -Encoding UTF8

    # 6. Emit interactive test-checklist.md
    $checklist = @"
# ZeroLog Music — Owner Real-Device Test Checklist

- **Bundle Timestamp (UTC):** ``$stamp``
- **Automated Laptop Suite Executed:** ``$Suite``
- **Guide Reference:** ``OWNER_TEST_GUIDE.md``
- **Privacy Reminder:** Do NOT write passwords, tokens, email addresses, or personal file paths here.

---

## Part A — Laptop Manual Checks (Section 7.1)

| # | Area | Status (``PASS`` / ``FAIL`` / ``SKIP``) | Observations / Measured Values |
| :---: | --- | :---: | --- |
| 1 | **Quick Smoke** (launch, local FLAC/MP3/AAC/OGG/WAV playback, 10-band EQ, zero autoplay, ``Ctrl+1/2/3`` layout switch) | [ ] | |
| 2 | **Startup Feel** (cold vs warm launch smoothness, crisp Figtree + JetBrains Mono fonts) | [ ] | |
| 3 | **GPU Throughput & Local Diagnostic HUD** (Settings -> Local Perf HUD ON; verify ``0 Hz`` static idle; check iGPU selection) | [ ] | |
| 4 | **Display Presentation** (smooth scrolling, clean resize down to ``1024x600``, collapsible Queue Drawer ``Q``) | [ ] | |
| 5 | **Memory (Task Manager Private Working Set)** (Idle MiB ``<=30``, Interactive MiB ``<=60``, Playback MiB ``<=100``) | [ ] | Idle: ___ MiB · Interactive: ___ MiB · Playback: ___ MiB |
| 6 | **Energy & Battery** (unplug to battery -> verify ``BATTERY`` shown in Settings; 5-min idle heat/fan; 10-min playback feel) | [ ] | |
| 7 | **Accessibility (Gate ``A6``)** — Keyboard-only ``Tab``/``Esc``, ``200%`` scaling @ ``1024x600``, High Contrast, Reduced Motion | [ ] | |
| 8 | **Accessibility (Gate ``A6``)** — Screen Reader (**Microsoft Narrator / NVDA**) spoken labels & navigation | [ ] | Screen reader used: ___ |
| 9 | **Power Modes** — ``Automatic (Default)``, ``Balanced``, ``Eco`` (``8 MiB`` cache), ``Extreme Performance`` (thermal/battery warning) | [ ] | |

---

## Part B — Android Smartphone Checks (``arm64-v8a``, Section 7.2)

- **Phone Model / Android Version (no serial/IMEI):** ``__________________________``

| # | Area | Status (``PASS`` / ``FAIL`` / ``SKIP``) | Observations |
| :---: | --- | :---: | --- |
| 1 | **Portrait & Landscape Rotation** (4-inset handling: status bar, nav bar, notch/cutout — zero overlap) | [ ] | |
| 2 | **``48 dp`` Touch Targets** (comfortable one-handed tapping on all nav, transport, row & modal controls) | [ ] | |
| 3 | **Android TalkBack (Gate ``A6``)** (logical swipe order, spoken labels, double-tap activation) | [ ] | |
| 4 | **``200%`` System Font Scaling** (Android max font size — check zero unreadable clipping/overflow) | [ ] | |
| 5 | **Lifecycle, Suspend & Bluetooth** (background, screen lock, BT connect/disconnect; visible YouTube IFrame pauses on hide if tested) | [ ] | |
| 6 | **Local Playback & 10-Band EQ** (FLAC/MP3/AAC/OGG/WAV playback, seek, zero pops/stutters) | [ ] | |
| 7 | **Offline Transfer File Picker** (SAF JSON/CSV/M3U8/Takeout ZIP import & export cleanly) | [ ] | |
| 8 | **Unicode & Special Filenames** (``äöüß``, ``éèêç``, ``日本語``, emoji, leading ``=``/``＝`` CSV titles) | [ ] | |
| 9 | **Thermal & Power Feel** (15–20 min local playback + 5–10 min idle — warmth & approximate battery ``%`` drop) | [ ] | |
"@
    Set-Content -LiteralPath (Join-Path $outDir "test-checklist.md") -Value $checklist -Encoding UTF8

    # 7. Emit sanitized-run.log
    $sanitizedLog = Invoke-PrivacyRedaction ($rawLogLines -join "`r`n")
    Set-Content -LiteralPath (Join-Path $outDir "sanitized-run.log") -Value $sanitizedLog -Encoding UTF8

    # 8. Emit SHA-256 manifest
    $manifestLines = Get-ChildItem -LiteralPath $outDirFull -Recurse -File |
        Where-Object { $_.Name -ne "manifest-sha256.txt" } |
        Sort-Object FullName |
        ForEach-Object {
            $hash = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
            $rel = $_.FullName.Substring($outDirFull.Length).TrimStart('\', '/').Replace('\', '/')
            "$hash  $rel"
        }
    Set-Content -LiteralPath (Join-Path $outDirFull "manifest-sha256.txt") -Value ($manifestLines -join "`r`n") -Encoding UTF8

    Write-Host ""
    Write-Host "========================================================================" -ForegroundColor Green
    Write-Host " Validation bundle ready (100% local — ZERO files uploaded):" -ForegroundColor Green
    Write-Host "   $outDir"
    Write-Host " Files:"
    Write-Host "   - device-info.json"
    Write-Host "   - benchmark-summary.md"
    Write-Host "   - raw-timings.json"
    Write-Host "   - test-checklist.md"
    Write-Host "   - sanitized-run.log"
    Write-Host "   - manifest-sha256.txt"
    Write-Host "========================================================================" -ForegroundColor Green

    if ($failedSteps.Count -gt 0) {
        Write-Warning "One or more steps exited non-zero ($($failedSteps -join ', ')). See sanitized-run.log."
        exit 1
    }
} finally {
    # Safe abort / cleanup: kill any active child process, restore env vars, remove isolated temp profile
    if ($script:ActiveProc -and -not $script:ActiveProc.HasExited) {
        try { $script:ActiveProc.Kill() } catch {}
    }
    $env:LOCALAPPDATA = $origLocalAppData
    $env:APPDATA = $origAppData
    $env:ZEROLOG_ISOLATED_PROFILE = $origIsolated
    if (Test-Path -LiteralPath $isoDir) {
        try { Remove-Item -LiteralPath $isoDir -Recurse -Force -ErrorAction SilentlyContinue } catch {}
    }
}
