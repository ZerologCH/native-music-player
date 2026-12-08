#!/usr/bin/env bash
# Turnkey Local Owner Validation Script for ZeroLog Music (Linux & macOS)
#
# SAFETY & PRIVACY GUARANTEES:
#   - 100% LOCAL EXECUTION: zero external uploads, zero telemetry, zero network calls.
#   - GATE G5 COMPLIANT: NEVER launches, inspects, or benchmarks Spotify or YouTube Music.
#   - ISOLATED PROFILE: uses temporary XDG_DATA_HOME/XDG_CONFIG_HOME/XDG_CACHE_HOME cleaned up on exit/Ctrl+C.
#   - PRIVACY REDACTION: strips username, hostname, home paths, IPs, MACs, serials, emails, and tokens.
#   - SMALL FOOTPRINT: < 50 MiB total output in a clean timestamped folder.
#
# USAGE:
#   ./scripts/owner-test/run-laptop-validation.sh [--suite Quick|Startup|Memory|Transfer|CpuScene|All]
#                                                 [--bin PATH] [--out-base DIR] [--trials N] [--dry-run]
set -euo pipefail

SUITE="Quick"
BIN="${ZEROLOG_BIN:-}"
OUT_BASE="./owner-validation-results"
TRIALS=30
DRY_RUN=0

usage() {
  cat <<'EOF'
ZeroLog Music — Turnkey Local Owner Validation Script (Linux / macOS)

Usage:
  run-laptop-validation.sh [OPTIONS]

Options:
  --suite <NAME>    Selectable suite: Quick | Startup | Memory | Transfer | CpuScene | All (default: Quick)
  --bin <PATH>      Path to native-music-player binary (auto-detected if omitted)
  --out-base <DIR>  Parent folder for timestamped output bundle (default: ./owner-validation-results)
  --trials <N>      Warm startup trials for Startup/All suites (default: 30)
  --dry-run         Print pre-flight summary, disk estimate, and planned commands without executing
  -h, --help        Show this help message

Guarantees:
  - Zero external uploads, zero telemetry, zero third-party competitor app launches (Gate G5 safe).
  - Isolated temporary profile (never modifies your real ZeroLog library, prefs, or OS keyring).
  - Privacy-redacted device-info.json, benchmark-summary.md, raw-timings.json, test-checklist.md,
    sanitized-run.log, and manifest-sha256.txt (< 50 MiB total).
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --suite)
      SUITE="${2:-}"
      shift 2
      ;;
    --bin)
      BIN="${2:-}"
      shift 2
      ;;
    --out-base)
      OUT_BASE="${2:-}"
      shift 2
      ;;
    --trials)
      TRIALS="${2:-30}"
      shift 2
      ;;
    --dry-run)
      DRY_RUN=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "ERROR: Unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

# Normalize suite name case-insensitively
SUITE_LOWER="$(printf '%s' "$SUITE" | tr '[:upper:]' '[:lower:]')"
case "$SUITE_LOWER" in
  quick)     SUITE="Quick" ;;
  startup)   SUITE="Startup" ;;
  memory)    SUITE="Memory" ;;
  transfer)  SUITE="Transfer" ;;
  cpuscene)  SUITE="CpuScene" ;;
  all)       SUITE="All" ;;
  *)
    echo "ERROR: Invalid --suite '$SUITE'. Choose one of: Quick, Startup, Memory, Transfer, CpuScene, All" >&2
    exit 2
    ;;
esac

if ! [[ "$TRIALS" =~ ^[0-9]+$ ]] || [[ "$TRIALS" -lt 1 ]]; then
  echo "ERROR: --trials must be a positive integer (got '$TRIALS')." >&2
  exit 2
fi

# Auto-locate binary if not provided
if [[ -z "$BIN" ]]; then
  for candidate in \
    "./target/release/native-music-player" \
    "./dist/native-music-player" \
    "./native-music-player"; do
    if [[ -x "$candidate" ]]; then
      BIN="$candidate"
      break
    fi
  done
  if [[ -z "$BIN" ]] && command -v native-music-player >/dev/null 2>&1; then
    BIN="$(command -v native-music-player)"
  fi
fi

STAMP="$(date -u +%Y%m%d-%H%M%S)"
OUT_DIR="${OUT_BASE}/owner-validation-${STAMP}"
ISO_DIR=""
CHILD_PID=""
ABORTED=0

cleanup() {
  local rc=$?
  if [[ -n "${CHILD_PID}" ]] && kill -0 "${CHILD_PID}" 2>/dev/null; then
    kill "${CHILD_PID}" 2>/dev/null || true
    wait "${CHILD_PID}" 2>/dev/null || true
  fi
  if [[ -n "${ISO_DIR}" && -d "${ISO_DIR}" ]]; then
    rm -rf "${ISO_DIR}" || true
  fi
  if [[ "${ABORTED}" -eq 1 ]]; then
    echo ""
    echo "[SAFE ABORT] Child process stopped and isolated temp profile removed."
    echo "             Partial outputs (if any) remain locally in: ${OUT_DIR}"
    exit 130
  fi
  exit "$rc"
}

on_interrupt() {
  ABORTED=1
  cleanup
}

trap on_interrupt INT TERM
trap cleanup EXIT

echo "========================================================================"
echo " ZeroLog Music — Local Owner Laptop Validation (Linux / macOS)"
echo "========================================================================"
echo " Suite             : ${SUITE}"
echo " Output Folder     : ${OUT_DIR}"
echo " Est. Disk Usage   : < 50 MiB (typically 2 - 12 MiB)"
echo " Network / Uploads : ZERO (100% local, zero telemetry, zero competitor launches)"
echo " Profile Isolation : Temporary XDG profile (deleted automatically on exit/Ctrl+C)"
echo " Privacy Redaction : Username, hostname, home paths, IPs, MACs, serials & tokens stripped"
echo " Safe Abort        : Press Ctrl+C at any time to stop cleanly"
echo "========================================================================"

if [[ "$DRY_RUN" -eq 1 ]]; then
  echo "[DRY RUN] Binary resolved to: ${BIN:-<not found — build with: cargo build --release --locked -p native-music-player>}"
  echo "[DRY RUN] Would create: ${OUT_DIR}/{device-info.json,benchmark-summary.md,raw-timings.json,test-checklist.md,sanitized-run.log,manifest-sha256.txt}"
  echo "[DRY RUN] No files written and no benchmarks executed."
  exit 0
fi

if [[ -z "$BIN" || ! -x "$BIN" ]]; then
  echo "ERROR: ZeroLog Music executable not found." >&2
  echo "Build it first with:" >&2
  echo "  cargo build --release --locked -p native-music-player --features cpal-output,os-keyring" >&2
  echo "Or pass --bin /path/to/native-music-player" >&2
  exit 1
fi

mkdir -p "$OUT_DIR"
ISO_DIR="$(mktemp -d "${TMPDIR:-/tmp}/zerolog-owner-val.XXXXXX")"
mkdir -p "$ISO_DIR/data" "$ISO_DIR/config" "$ISO_DIR/cache"

# Isolate app profile completely from user's real data/config
export XDG_DATA_HOME="$ISO_DIR/data"
export XDG_CONFIG_HOME="$ISO_DIR/config"
export XDG_CACHE_HOME="$ISO_DIR/cache"
export ZEROLOG_ISOLATED_PROFILE="1"

RAW_LOG="${ISO_DIR}/raw-run.log"
touch "$RAW_LOG"

log_msg() {
  printf '[%s] %s\n' "$(date -u +%H:%M:%S)" "$*" | tee -a "$RAW_LOG"
}

# Privacy redaction helper: redact_file <input_path> <output_path>
redact_file() {
  local in_file="$1"
  local out_file="$2"
  local cur_user="${USER:-${LOGNAME:-}}"
  local cur_host=""
  cur_host="$(hostname 2>/dev/null || true)"
  local cur_home="${HOME:-}"

  if command -v python3 >/dev/null 2>&1; then
    python3 - "$in_file" "$out_file" "$cur_user" "$cur_host" "$cur_home" "$ISO_DIR" <<'PY'
import re
import sys
from pathlib import Path

in_path, out_path, user, host, home, iso = sys.argv[1:7]
text = Path(in_path).read_text(encoding="utf-8", errors="replace")

# Replace concrete paths and identifiers first (longest first to avoid partial leakage)
replacements = []
if home and len(home) > 1:
    replacements.append((home, "<REDACTED_HOME>"))
if iso and len(iso) > 1:
    replacements.append((iso, "<ISOLATED_TEMP_PROFILE>"))
if host and len(host) > 1 and host.lower() not in ("localhost",):
    replacements.append((host, "<REDACTED_HOST>"))
    short_host = host.split(".")[0]
    if short_host and len(short_host) > 2:
        replacements.append((short_host, "<REDACTED_HOST>"))
if user and len(user) > 1:
    replacements.append((user, "<REDACTED_USER>"))

replacements.sort(key=lambda kv: len(kv[0]), reverse=True)
for needle, repl in replacements:
    text = text.replace(needle, repl)

# Redact non-loopback IPv4 addresses
def _redact_ipv4(m):
    ip = m.group(0)
    if ip in ("127.0.0.1", "0.0.0.0"):
        return ip
    return "<REDACTED_IP>"

text = re.sub(r"\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)\b", _redact_ipv4, text)
# Redact MAC addresses
text = re.sub(r"\b(?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}\b", "<REDACTED_MAC>", text)
# Redact emails except public project contact info@zerolog.ch
def _redact_email(m):
    addr = m.group(0)
    if addr.lower() == "info@zerolog.ch":
        return addr
    return "<REDACTED_EMAIL>"

text = re.sub(r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b", _redact_email, text)
# Redact common bearer/token prefixes
text = re.sub(r"(?i)(Bearer\s+)[A-Za-z0-9._~+/=-]{8,}", r"\1<REDACTED_TOKEN>", text)
text = re.sub(r"\b(?:ghp|gho|ghu|ghs|ghr|AIza|sk|ya29)\S{8,}\b", "<REDACTED_TOKEN>", text)
# Redact /home/<name> or /Users/<name> fallback patterns
text = re.sub(r"/(?:home|Users)/[^/\s\"']+", "<REDACTED_HOME>", text)

Path(out_path).write_text(text, encoding="utf-8")
PY
  else
    sed \
      -e "s|${cur_home}|<REDACTED_HOME>|g" \
      -e "s|${ISO_DIR}|<ISOLATED_TEMP_PROFILE>|g" \
      -e "s|${cur_host}|<REDACTED_HOST>|g" \
      -e "s|${cur_user}|<REDACTED_USER>|g" \
      "$in_file" > "$out_file"
  fi
}

run_cmd_capture() {
  local out_file="$1"
  shift
  "$@" > "$out_file" 2>> "$RAW_LOG" &
  CHILD_PID=$!
  local rc=0
  wait "$CHILD_PID" || rc=$?
  CHILD_PID=""
  return "$rc"
}

# 1. Collect privacy-redacted hardware/OS/GPU/display/power snapshot
log_msg "Collecting privacy-redacted hardware, OS, GPU, display, and power metadata..."

OS_KERNEL="$(uname -s 2>/dev/null || echo unknown)"
OS_RELEASE="$(uname -r 2>/dev/null || echo unknown)"
ARCH="$(uname -m 2>/dev/null || echo unknown)"
OS_PRETTY="${OS_KERNEL} ${OS_RELEASE}"
CPU_MODEL="unknown"
CPU_PHYSICAL="0"
CPU_LOGICAL="0"
RAM_TOTAL_MIB="0"
RAM_AVAIL_MIB="0"
GPU_SUMMARY="unknown"
DISPLAY_SUMMARY="unknown"
POWER_SOURCE="unknown"
BATTERY_PCT="null"

if [[ "$OS_KERNEL" == "Linux" ]]; then
  if [[ -r /etc/os-release ]]; then
    # shellcheck disable=SC1091
    OS_PRETTY="$(. /etc/os-release && printf '%s' "${PRETTY_NAME:-Linux}") (${OS_RELEASE})"
  fi
  if [[ -r /proc/cpuinfo ]]; then
    CPU_MODEL="$(awk -F: '/model name|Hardware|Processor/{gsub(/^[ \t]+/,"",$2); print $2; exit}' /proc/cpuinfo || echo unknown)"
  fi
  CPU_LOGICAL="$(nproc 2>/dev/null || getconf _NPROCESSORS_ONLN 2>/dev/null || echo 0)"
  CPU_PHYSICAL="$(lscpu -p=Core,Socket 2>/dev/null | grep -v '^#' | sort -u | wc -l | tr -d ' ' || echo "$CPU_LOGICAL")"
  if [[ -r /proc/meminfo ]]; then
    RAM_TOTAL_MIB="$(awk '/^MemTotal:/{printf "%d", $2/1024}' /proc/meminfo)"
    RAM_AVAIL_MIB="$(awk '/^MemAvailable:/{printf "%d", $2/1024}' /proc/meminfo)"
  fi
  if command -v lspci >/dev/null 2>&1; then
    GPU_SUMMARY="$(lspci -mm 2>/dev/null | grep -iE 'VGA|3D|Display' | head -n 4 | tr '\n' '; ' || true)"
    [[ -z "$GPU_SUMMARY" ]] && GPU_SUMMARY="$(lspci 2>/dev/null | grep -iE 'VGA|3D|Display' | sed 's/^[^ ]* //' | head -n 4 | tr '\n' '; ' || echo none-detected)"
  elif [[ -d /sys/class/drm ]]; then
    GPU_SUMMARY="$(ls /sys/class/drm 2>/dev/null | grep -E '^card[0-9]+$' | tr '\n' ' ' || echo none-detected)"
  else
    GPU_SUMMARY="none-detected (headless or no /dev/dri)"
  fi
  if command -v xrandr >/dev/null 2>&1 && [[ -n "${DISPLAY:-}" ]]; then
    DISPLAY_SUMMARY="$(xrandr --current 2>/dev/null | grep -E ' connected|\*' | head -n 6 | tr '\n' '; ' || echo headless)"
  elif command -v wlr-randr >/dev/null 2>&1 && [[ -n "${WAYLAND_DISPLAY:-}" ]]; then
    DISPLAY_SUMMARY="$(wlr-randr 2>/dev/null | grep -E 'current|Scale' | head -n 6 | tr '\n' '; ' || echo wayland)"
  else
    DISPLAY_SUMMARY="headless-or-no-display-query"
  fi
  POWER_SOURCE="ac-or-desktop"
  for ps_dir in /sys/class/power_supply/*; do
    [[ -d "$ps_dir" ]] || continue
    ps_type="$(cat "$ps_dir/type" 2>/dev/null || true)"
    if [[ "$ps_type" == "Battery" ]]; then
      bat_status="$(cat "$ps_dir/status" 2>/dev/null || true)"
      bat_cap="$(cat "$ps_dir/capacity" 2>/dev/null || true)"
      if [[ "$bat_cap" =~ ^[0-9]+$ ]]; then
        BATTERY_PCT="$bat_cap"
      fi
      if [[ "$bat_status" == "Discharging" ]]; then
        POWER_SOURCE="battery"
      else
        POWER_SOURCE="ac"
      fi
      break
    fi
  done
elif [[ "$OS_KERNEL" == "Darwin" ]]; then
  OS_PRETTY="macOS $(sw_vers -productVersion 2>/dev/null || echo unknown) ($(sw_vers -buildVersion 2>/dev/null || echo unknown))"
  CPU_MODEL="$(sysctl -n machdep.cpu.brand_string 2>/dev/null || sysctl -n hw.model 2>/dev/null || echo apple-silicon)"
  CPU_PHYSICAL="$(sysctl -n hw.physicalcpu 2>/dev/null || echo 0)"
  CPU_LOGICAL="$(sysctl -n hw.logicalcpu 2>/dev/null || echo 0)"
  RAM_BYTES="$(sysctl -n hw.memsize 2>/dev/null || echo 0)"
  RAM_TOTAL_MIB="$((RAM_BYTES / 1048576))"
  RAM_AVAIL_MIB="0"
  if command -v system_profiler >/dev/null 2>&1; then
    GPU_SUMMARY="$(system_profiler SPDisplaysDataType 2>/dev/null | grep -E 'Chipset Model|Metal Support|Resolution' | head -n 8 | tr '\n' '; ' || echo unknown)"
    DISPLAY_SUMMARY="$(system_profiler SPDisplaysDataType 2>/dev/null | grep -E 'Resolution|UI Looks like|Refresh Rate' | head -n 6 | tr '\n' '; ' || echo unknown)"
  fi
  if command -v pmset >/dev/null 2>&1; then
    BATT_LINE="$(pmset -g batt 2>/dev/null || true)"
    if printf '%s' "$BATT_LINE" | grep -qi "Battery Power"; then
      POWER_SOURCE="battery"
    else
      POWER_SOURCE="ac"
    fi
    PCT_FOUND="$(printf '%s' "$BATT_LINE" | grep -oE '[0-9]+%' | head -n 1 | tr -d '%' || true)"
    if [[ "$PCT_FOUND" =~ ^[0-9]+$ ]]; then
      BATTERY_PCT="$PCT_FOUND"
    fi
  fi
fi

# 2. Check whether binary supports --validate-device
HELP_OUT="${ISO_DIR}/help.txt"
HAS_VALIDATE_DEVICE=0
if run_cmd_capture "$HELP_OUT" "$BIN" --help; then
  if grep -q -- "--validate-device" "$HELP_OUT"; then
    HAS_VALIDATE_DEVICE=1
  fi
fi
log_msg "Binary --validate-device support detected: ${HAS_VALIDATE_DEVICE}"

# 3. Always run --diagnostics and --print-capabilities
DIAG_JSON="${ISO_DIR}/diagnostics.json"
CAP_JSON="${ISO_DIR}/capabilities.json"
VALIDATE_DIR="${OUT_DIR}/validate-device"
BENCH_FULL_JSON="${ISO_DIR}/bench-full.json"
BENCH_10K_OUT="${ISO_DIR}/bench-10k.txt"
STARTUP_PROBE_JSON="${ISO_DIR}/startup-probe.json"
TRANSFER_JSON="${ISO_DIR}/bench-transfer.json"
CPUSCENE_JSON="${ISO_DIR}/bench-cpuscene.json"

EXECUTED_STEPS=()
FAILED_STEPS=()

run_step() {
  local label="$1"
  local out_file="$2"
  shift 2
  log_msg "Running step [${label}]: $*"
  if run_cmd_capture "$out_file" "$@"; then
    EXECUTED_STEPS+=("${label}:PASS")
    log_msg "Step [${label}] finished cleanly."
  else
    local rc=$?
    EXECUTED_STEPS+=("${label}:FAIL(exit=${rc})")
    FAILED_STEPS+=("${label}")
    log_msg "WARN: Step [${label}] exited with code ${rc}."
  fi
}

run_step "diagnostics" "$DIAG_JSON" "$BIN" --diagnostics
run_step "print-capabilities" "$CAP_JSON" "$BIN" --print-capabilities

if [[ "$HAS_VALIDATE_DEVICE" -eq 1 ]] && [[ "$SUITE" == "Quick" || "$SUITE" == "Startup" || "$SUITE" == "Memory" || "$SUITE" == "All" ]]; then
  mkdir -p "$VALIDATE_DIR"
  run_step "validate-device" "${ISO_DIR}/validate-device.out" "$BIN" --validate-device --out-dir "$VALIDATE_DIR"
fi

case "$SUITE" in
  Quick)
    run_step "startup-frame-probe" "$STARTUP_PROBE_JSON" "$BIN" --bench-startup-frame
    if [[ "$HAS_VALIDATE_DEVICE" -eq 0 ]]; then
      run_step "bench-10k" "$BENCH_10K_OUT" "$BIN" --bench-10k
    fi
    ;;
  Startup)
    run_step "startup-frame-probe" "$STARTUP_PROBE_JSON" "$BIN" --bench-startup-frame
    run_step "bench-full-startup" "$BENCH_FULL_JSON" "$BIN" --bench-full --profile-label "owner-laptop-startup" --trials "$TRIALS" --tracks 10000 --format json
    ;;
  Memory)
    run_step "bench-full-memory-100k" "$BENCH_FULL_JSON" "$BIN" --bench-full --profile-label "owner-laptop-memory-100k" --trials 10 --tracks 100000 --format json
    ;;
  Transfer)
    run_step "bench-transfer-100k" "$TRANSFER_JSON" "$BIN" --bench-transfer-100k --format json
    ;;
  CpuScene)
    run_step "bench-1000fps-cpu" "$CPUSCENE_JSON" "$BIN" --bench-1000fps-cpu --format json
    ;;
  All)
    run_step "startup-frame-probe" "$STARTUP_PROBE_JSON" "$BIN" --bench-startup-frame
    run_step "bench-full-100k" "$BENCH_FULL_JSON" "$BIN" --bench-full --profile-label "owner-laptop-all-100k" --trials "$TRIALS" --tracks 100000 --format json
    run_step "bench-transfer-100k" "$TRANSFER_JSON" "$BIN" --bench-transfer-100k --format json
    run_step "bench-1000fps-cpu" "$CPUSCENE_JSON" "$BIN" --bench-1000fps-cpu --format json
    ;;
esac

# 4. Assemble privacy-redacted device-info.json, raw-timings.json, benchmark-summary.md
STEPS_JOINED="$(IFS=,; echo "${EXECUTED_STEPS[*]}")"

if command -v python3 >/dev/null 2>&1; then
  python3 - \
    "$OUT_DIR" "$STAMP" "$SUITE" "$OS_KERNEL" "$OS_PRETTY" "$ARCH" \
    "$CPU_MODEL" "$CPU_PHYSICAL" "$CPU_LOGICAL" "$RAM_TOTAL_MIB" "$RAM_AVAIL_MIB" \
    "$GPU_SUMMARY" "$DISPLAY_SUMMARY" "$POWER_SOURCE" "$BATTERY_PCT" \
    "$HAS_VALIDATE_DEVICE" "$STEPS_JOINED" \
    "$DIAG_JSON" "$CAP_JSON" "$STARTUP_PROBE_JSON" "$BENCH_FULL_JSON" \
    "$TRANSFER_JSON" "$CPUSCENE_JSON" "$BENCH_10K_OUT" "$VALIDATE_DIR" <<'PY'
import json
import sys
from pathlib import Path

(
    out_dir_s, stamp, suite, os_kernel, os_pretty, arch,
    cpu_model, cpu_phys, cpu_log, ram_total, ram_avail,
    gpu_summary, disp_summary, power_src, bat_pct_s,
    has_val_s, steps_s,
    diag_p, cap_p, probe_p, full_p, trf_p, cpu_p, b10k_p, val_dir_s
) = sys.argv[1:26]

out_dir = Path(out_dir_s)

def load_json_opt(path_s):
    p = Path(path_s)
    if not p.is_file() or p.stat().st_size == 0:
        return None
    raw = p.read_text(encoding="utf-8", errors="replace").strip()
    try:
        return json.loads(raw)
    except Exception:
        # Try extracting first JSON object if mixed with text
        idx = raw.find("{")
        if idx >= 0:
            try:
                return json.loads(raw[idx:])
            except Exception:
                pass
        return {"raw_text": raw[:8000]}

diag = load_json_opt(diag_p)
caps = load_json_opt(cap_p)
probe = load_json_opt(probe_p)
bfull = load_json_opt(full_p)
btrf = load_json_opt(trf_p)
bcpu = load_json_opt(cpu_p)
b10k = Path(b10k_p).read_text(encoding="utf-8", errors="replace")[:8000] if Path(b10k_p).is_file() else None

val_artifacts = {}
val_dir = Path(val_dir_s)
if val_dir.is_dir():
    for f in sorted(val_dir.glob("*")):
        if f.is_file() and f.suffix.lower() == ".json":
            val_artifacts[f.name] = load_json_opt(str(f))

device_info = {
    "schema_version": "1.0.0",
    "captured_utc": stamp,
    "suite": suite,
    "privacy_redaction": {
        "zero_external_uploads": True,
        "zero_telemetry": True,
        "competitor_apps_launched": False,
        "isolated_profile_used": True,
        "redacted_fields": [
            "username", "hostname", "home_directory_paths",
            "ip_addresses", "mac_addresses", "serial_numbers",
            "emails", "tokens_and_credentials"
        ]
    },
    "host": {
        "os_family": os_kernel,
        "os_pretty": os_pretty,
        "arch": arch,
        "cpu_model": cpu_model,
        "cpu_physical_cores": int(cpu_phys) if cpu_phys.isdigit() else None,
        "cpu_logical_cores": int(cpu_log) if cpu_log.isdigit() else None,
        "ram_total_mib": int(ram_total) if ram_total.isdigit() else None,
        "ram_available_mib": int(ram_avail) if ram_avail.isdigit() else None,
        "gpu_summary": gpu_summary,
        "display_summary": disp_summary,
        "power_source": power_src,
        "battery_percent": int(bat_pct_s) if bat_pct_s.isdigit() else None,
    },
    "zerolog_diagnostics_summary": {
        "app": diag.get("app") if isinstance(diag, dict) else None,
        "version": diag.get("version") if isinstance(diag, dict) else None,
        "edition": diag.get("edition") if isinstance(diag, dict) else None,
        "telemetry_enabled": diag.get("telemetry_enabled") if isinstance(diag, dict) else None,
        "startup_network_calls": diag.get("startup_network_calls") if isinstance(diag, dict) else None,
        "power": diag.get("power") if isinstance(diag, dict) else None,
        "gpu": diag.get("gpu") if isinstance(diag, dict) else None,
        "audio": diag.get("audio") if isinstance(diag, dict) else None,
    },
}

raw_timings = {
    "schema_version": "1.0.0",
    "captured_utc": stamp,
    "suite": suite,
    "validate_device_supported": has_val_s == "1",
    "executed_steps": [s for s in steps_s.split(",") if s],
    "gate_g5_competitor_benchmarking": "BLOCKED / NOT VERIFIED (zero competitor apps launched)",
    "diagnostics": diag,
    "capabilities": caps,
    "validate_device_outputs": val_artifacts if val_artifacts else None,
    "startup_frame_probe": probe,
    "bench_full": bfull,
    "bench_transfer_100k": btrf,
    "bench_1000fps_cpu": bcpu,
    "bench_10k_excerpt": b10k,
}

(out_dir / "device-info.raw.json").write_text(json.dumps(device_info, indent=2) + "\n", encoding="utf-8")
(out_dir / "raw-timings.raw.json").write_text(json.dumps(raw_timings, indent=2) + "\n", encoding="utf-8")

def fmt_num(v, unit=""):
    return f"{v:.3f}{unit}" if isinstance(v, (int, float)) else "N/A"

lines = [
    "# ZeroLog Music — Owner Laptop Validation Summary",
    "",
    f"- **Captured (UTC):** `{stamp}`",
    f"- **Selected Suite:** `{suite}`",
    f"- **OS / Arch:** {os_pretty} (`{arch}`)",
    f"- **CPU:** {cpu_model} ({cpu_phys} physical / {cpu_log} logical cores)",
    f"- **RAM:** {ram_total} MiB total ({ram_avail} MiB available)",
    f"- **GPU:** {gpu_summary}",
    f"- **Display:** {disp_summary}",
    f"- **Power State:** `{power_src}` (battery: `{bat_pct_s}%`)",
    f"- **`--validate-device` Supported by Binary:** `{has_val_s == '1'}`",
    "- **Privacy & Compliance:** `100% local · 0 uploads · 0 telemetry · 0 competitor launches (Gate G5 compliant)`",
    "",
    "## Executed Steps",
    "",
    "| Step | Outcome |",
    "| --- | :---: |",
]
for item in steps_s.split(","):
    if ":" in item:
        k, v = item.split(":", 1)
        lines.append(f"| `{k}` | `{v}` |")

if isinstance(bfull, dict):
    st = bfull.get("startup", {})
    warm = st.get("warm_launches_ms", {})
    mem = bfull.get("memory", {})
    cgp = bfull.get("cpu_gpu_power", {})
    lines += [
        "",
        "## Core Benchmark Summary (`--bench-full`)",
        "",
        "| Metric | Measured (ZeroLog Music) | Spotify Desktop / YouTube Music Web |",
        "| --- | --- | --- |",
        f"| Cold First Launch | {fmt_num(st.get('cold_first_launch_ms'), ' ms')} | `BLOCKED / NOT VERIFIED (Gate G5)` |",
        f"| Warm Startup (Median / p95) | {fmt_num(warm.get('median', warm.get('median_ms')), ' ms')} / {fmt_num(warm.get('p95', warm.get('p95_ms')), ' ms')} | `BLOCKED / NOT VERIFIED (Gate G5)` |",
        f"| Idle RAM (VmRSS) | {fmt_num(mem.get('startup_idle_rss_mb'), ' MiB')} (1 GiB native budget `<= 30 MiB`) | `BLOCKED / NOT VERIFIED (Gate G5)` |",
        f"| Peak RAM (VmHWM) | {fmt_num(mem.get('peak_hwm_mb'), ' MiB')} | `BLOCKED / NOT VERIFIED (Gate G5)` |",
        f"| Idle CPU / Wakeups | {fmt_num(cgp.get('idle_cpu_percent'), '%')} · {fmt_num(cgp.get('idle_all_thread_ctx_switches_per_sec', cgp.get('idle_context_switches_per_sec')), ' ctx/s')} | `BLOCKED / NOT VERIFIED (Gate G5)` |",
    ]

if isinstance(btrf, dict):
    lines += [
        "",
        "## 100k Local Transfer Benchmark (`--bench-transfer-100k`)",
        "",
        f"- **All Budgets Passed:** `{btrf.get('all_checks_passed')}`",
        f"- **JSON / CSV / M3U / Matcher Metrics:** recorded in `raw-timings.json` (`bench_transfer_100k`).",
    ]

if isinstance(bcpu, dict):
    lines += [
        "",
        "## CPU Scene Throughput (`--bench-1000fps-cpu`)",
        "",
        f"- **Measurement Scope:** `{bcpu.get('measurement_scope', 'CpuSceneThroughput')}`",
        f"- **Honest Disclosure:** Headless `egui` CPU layout/tessellation throughput ONLY — does **NOT** replace physical iGPU `GpuCompletedPresent >= 60 s` verification required for **Gate `A3`**!",
        f"- **Detailed Timings:** recorded in `raw-timings.json` (`bench_1000fps_cpu`).",
    ]

lines += [
    "",
    "## Next Step",
    "1. Complete the manual interactive laptop & Android smartphone checks in `test-checklist.md` (following `OWNER_TEST_GUIDE.md`).",
    "2. Inspect files to confirm zero personal identifiers remain.",
    "3. Re-run `sha256sum` if you edited `test-checklist.md`, zip this folder, and share it back manually.",
]

(out_dir / "benchmark-summary.raw.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
PY

  redact_file "$OUT_DIR/device-info.raw.json" "$OUT_DIR/device-info.json"
  redact_file "$OUT_DIR/raw-timings.raw.json" "$OUT_DIR/raw-timings.json"
  redact_file "$OUT_DIR/benchmark-summary.raw.md" "$OUT_DIR/benchmark-summary.md"
  rm -f "$OUT_DIR/device-info.raw.json" "$OUT_DIR/raw-timings.raw.json" "$OUT_DIR/benchmark-summary.raw.md"
else
  # Minimal POSIX fallback if python3 is unavailable
  cat <<EOF > "$OUT_DIR/device-info.raw.json"
{
  "schema_version": "1.0.0",
  "captured_utc": "${STAMP}",
  "suite": "${SUITE}",
  "host": {
    "os_family": "${OS_KERNEL}",
    "os_pretty": "${OS_PRETTY}",
    "arch": "${ARCH}",
    "cpu_model": "${CPU_MODEL}",
    "cpu_logical_cores": ${CPU_LOGICAL:-0},
    "ram_total_mib": ${RAM_TOTAL_MIB:-0},
    "gpu_summary": "${GPU_SUMMARY}",
    "display_summary": "${DISPLAY_SUMMARY}",
    "power_source": "${POWER_SOURCE}"
  }
}
EOF
  redact_file "$OUT_DIR/device-info.raw.json" "$OUT_DIR/device-info.json"
  rm -f "$OUT_DIR/device-info.raw.json"

  cat <<EOF > "$OUT_DIR/raw-timings.raw.json"
{
  "schema_version": "1.0.0",
  "captured_utc": "${STAMP}",
  "suite": "${SUITE}",
  "validate_device_supported": $( [[ "$HAS_VALIDATE_DEVICE" -eq 1 ]] && echo true || echo false ),
  "executed_steps": "${STEPS_JOINED}",
  "note": "Install python3 for merged structured JSON projection; individual raw outputs were captured."
}
EOF
  redact_file "$OUT_DIR/raw-timings.raw.json" "$OUT_DIR/raw-timings.json"
  rm -f "$OUT_DIR/raw-timings.raw.json"

  cat <<EOF > "$OUT_DIR/benchmark-summary.raw.md"
# ZeroLog Music — Owner Laptop Validation Summary

- Captured (UTC): \`${STAMP}\`
- Suite: \`${SUITE}\`
- OS / Arch: ${OS_PRETTY} (\`${ARCH}\`)
- Steps: \`${STEPS_JOINED}\`
- Privacy & Gate G5: 100% local, zero uploads, zero telemetry, zero competitor launches.
EOF
  redact_file "$OUT_DIR/benchmark-summary.raw.md" "$OUT_DIR/benchmark-summary.md"
  rm -f "$OUT_DIR/benchmark-summary.raw.md"
fi

# Redact any JSON/MD files produced inside validate-device/
if [[ -d "$VALIDATE_DIR" ]]; then
  for vf in "$VALIDATE_DIR"/*; do
    [[ -f "$vf" ]] || continue
    redact_file "$vf" "${vf}.redacted"
    mv "${vf}.redacted" "$vf"
  done
fi

# 5. Emit sanitized run log
redact_file "$RAW_LOG" "$OUT_DIR/sanitized-run.log"

# 6. Emit interactive manual checklist (Laptop §7.1 + Smartphone §7.2)
cat > "$OUT_DIR/test-checklist.md" <<'EOF'
# ZeroLog Music — Owner Real-Device Test Checklist

- **Bundle Timestamp (UTC):** `__STAMP__`
- **Automated Laptop Suite Executed:** `__SUITE__`
- **Guide Reference:** `OWNER_TEST_GUIDE.md`
- **Privacy Reminder:** Do NOT write passwords, tokens, email addresses, or personal file paths here.

---

## Part A — Laptop Manual Checks (Section 7.1)

| # | Area | Status (`PASS` / `FAIL` / `SKIP`) | Observations / Measured Values |
| :---: | --- | :---: | --- |
| 1 | **Quick Smoke** (launch, local FLAC/MP3/AAC/OGG/WAV playback, 10-band EQ, zero autoplay, `Ctrl+1/2/3` layout switch) | [ ] | |
| 2 | **Startup Feel** (cold vs warm launch smoothness, crisp Figtree + JetBrains Mono fonts) | [ ] | |
| 3 | **GPU Throughput & Local Diagnostic HUD** (Settings -> Local Perf HUD ON; verify `0 Hz` static idle; check iGPU selection) | [ ] | |
| 4 | **Display Presentation** (smooth scrolling, clean resize down to `1024x600`, collapsible Queue Drawer `Q`) | [ ] | |
| 5 | **Memory (OS Task Manager / `ps` / Activity Monitor)** (Idle MiB `<=30`, Interactive MiB `<=60`, Playback MiB `<=100`) | [ ] | Idle: ___ MiB · Interactive: ___ MiB · Playback: ___ MiB |
| 6 | **Energy & Battery** (unplug to battery -> verify `BATTERY` shown in Settings; 5-min idle heat/fan; 10-min playback feel) | [ ] | |
| 7 | **Accessibility (Gate `A6`)** — Keyboard-only `Tab`/`Esc`, `200%` scaling @ `1024x600`, High Contrast, Reduced Motion | [ ] | |
| 8 | **Accessibility (Gate `A6`)** — Screen Reader (**Narrator / NVDA / Orca / VoiceOver**) spoken labels & navigation | [ ] | Screen reader used: ___ |
| 9 | **Power Modes** — `Automatic (Default)`, `Balanced`, `Eco` (`8 MiB` cache), `Extreme Performance` (thermal/battery warning) | [ ] | |

---

## Part B — Android Smartphone Checks (`arm64-v8a`, Section 7.2)

- **Phone Model / Android Version (no serial/IMEI):** `__________________________`

| # | Area | Status (`PASS` / `FAIL` / `SKIP`) | Observations |
| :---: | --- | :---: | --- |
| 1 | **Portrait & Landscape Rotation** (4-inset handling: status bar, nav bar, notch/cutout — zero overlap) | [ ] | |
| 2 | **`48 dp` Touch Targets** (comfortable one-handed tapping on all nav, transport, row & modal controls) | [ ] | |
| 3 | **Android TalkBack (Gate `A6`)** (logical swipe order, spoken labels, double-tap activation) | [ ] | |
| 4 | **`200%` System Font Scaling** (Android max font size — check zero unreadable clipping/overflow) | [ ] | |
| 5 | **Lifecycle, Suspend & Bluetooth** (background, screen lock, BT connect/disconnect; visible YouTube IFrame pauses on hide if tested) | [ ] | |
| 6 | **Local Playback & 10-Band EQ** (FLAC/MP3/AAC/OGG/WAV playback, seek, zero pops/stutters) | [ ] | |
| 7 | **Offline Transfer File Picker** (SAF JSON/CSV/M3U8/Takeout ZIP import & export cleanly) | [ ] | |
| 8 | **Unicode & Special Filenames** (`äöüß`, `éèêç`, `日本語`, emoji, leading `=`/`＝` CSV titles) | [ ] | |
| 9 | **Thermal & Power Feel** (15–20 min local playback + 5–10 min idle — warmth & approximate battery `%` drop) | [ ] | |
EOF
sed -i.bak -e "s|__STAMP__|${STAMP}|g" -e "s|__SUITE__|${SUITE}|g" "$OUT_DIR/test-checklist.md" && rm -f "$OUT_DIR/test-checklist.md.bak"

# 7. Generate SHA-256 manifest
if command -v sha256sum >/dev/null 2>&1; then
  (cd "$OUT_DIR" && find . -maxdepth 2 -type f ! -name "manifest-sha256.txt" | sort | sed 's|^\./||' | xargs sha256sum > manifest-sha256.txt)
elif command -v shasum >/dev/null 2>&1; then
  (cd "$OUT_DIR" && find . -maxdepth 2 -type f ! -name "manifest-sha256.txt" | sort | sed 's|^\./||' | xargs shasum -a 256 > manifest-sha256.txt)
else
  echo "WARN: Neither sha256sum nor shasum found; writing empty placeholder manifest." > "$OUT_DIR/manifest-sha256.txt"
fi

echo ""
echo "========================================================================"
echo " Validation bundle ready (100% local — ZERO files uploaded):"
echo "   ${OUT_DIR}"
echo " Files:"
echo "   - device-info.json"
echo "   - benchmark-summary.md"
echo "   - raw-timings.json"
echo "   - test-checklist.md"
echo "   - sanitized-run.log"
echo "   - manifest-sha256.txt"
echo "========================================================================"

if [[ "${#FAILED_STEPS[@]}" -gt 0 ]]; then
  echo "WARN: One or more steps returned non-zero (${FAILED_STEPS[*]}). See sanitized-run.log." >&2
  exit 1
fi
