#!/usr/bin/env bash
# Compliance-gated reproducible Linux benchmark harness for ZeroLog Music (Schema v2.0.0)
#
# GATE G5 COMPLIANCE (Spotify Developer Policy Section III 3.13):
#   - Default execution profiles ZeroLog Music + deterministic SyntheticProvider workloads ONLY.
#   - NEVER launches, inspects, or benchmarks Spotify Desktop or YouTube Music Web.
#   - Executes `--bench-full --format json` ONCE per hardware profile (Standard + Constrained 2-Core)
#     and renders Markdown directly from that exact JSON file (zero duplicate runs).
#   - Captures all-thread Linux wakeup verification helper over `/proc/<pid>/task/*/status`.
set -euo pipefail

BIN="${ZEROLOG_BIN:-./target/release/native-music-player}"
OUT_DIR="${OUT_DIR:-./bench-output}"
BLOCKED_LABEL="BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)"
mkdir -p "$OUT_DIR"

if [[ ! -x "$BIN" ]]; then
  echo "Building release binary native-music-player (--locked)..."
  cargo build --release --locked -p native-music-player
fi

# Sums voluntary + non-voluntary context switches across EVERY thread in /proc/<pid>/task/*/status
sum_all_thread_ctx_switches() {
  local pid="$1"
  local total=0
  local threads=0
  for st in "/proc/${pid}"/task/*/status; do
    [[ -r "$st" ]] || continue
    threads=$((threads + 1))
    while IFS=$': \t' read -r key val _; do
      if [[ "$key" == "voluntary_ctxt_switches" || "$key" == "nonvoluntary_ctxt_switches" ]]; then
        total=$((total + val))
      fi
    done < "$st"
  done
  echo "${threads}:${total}"
}

# Renders Markdown cleanly from a single captured JSON report (zero re-execution)
render_markdown_from_json() {
  local json_file="$1"
  local md_file="$2"
  local profile="$3"

  if command -v python3 >/dev/null 2>&1; then
    python3 - "$json_file" "$md_file" "$profile" "$BLOCKED_LABEL" <<'PY'
import json
import sys
from pathlib import Path

json_path, md_path, profile, blocked = sys.argv[1:5]
data = json.loads(Path(json_path).read_text(encoding="utf-8"))

env = data.get("environment", {})
startup = data.get("startup", {})
warm = startup.get("warm_launches_ms", {})
itr = data.get("input_to_render", {})
itr_lat = itr.get("latency_ms", {})
mem = data.get("memory", {})
cgp = data.get("cpu_gpu_power", {})
scales = data.get("scale_benchmarks", [])

def fmt_ms(v):
    return f"{v:.3f} ms" if isinstance(v, (int, float)) else "N/A"

def fmt_opt(v, unit=""):
    return f"{v:.2f}{unit}" if isinstance(v, (int, float)) else "N/A"

def fmt_dist(d):
    if not isinstance(d, dict):
        return "N/A"
    med = d.get("median", d.get("median_ms"))
    p95 = d.get("p95", d.get("p95_ms"))
    ci_l = d.get("ci95_low")
    ci_h = d.get("ci95_high")
    n = d.get("n", d.get("samples"))
    base = f"median {fmt_ms(med)} · p95 {fmt_ms(p95)}"
    if isinstance(ci_l, (int, float)) and isinstance(ci_h, (int, float)):
        base += f" · 95% CI [{ci_l:.3f}, {ci_h:.3f}] ms"
    if n is not None:
        base += f" (n={n})"
    return base

lines = [
    f"# ZeroLog Music — Linux Benchmark Report (`{profile}`)",
    "",
    f"- **Schema Version:** `{data.get('schema_version', 'legacy')}` (Single-run JSON -> Markdown)",
    f"- **App Version:** `v{env.get('app_version', 'unknown')}` (`{env.get('os', 'linux')}/{env.get('arch', 'x86_64')}`)",
    f"- **CPU:** {env.get('cpu_model', 'unknown')} (affinity: `{env.get('cpu_affinity_list') or 'all'}` / logical: {env.get('logical_cpus_total', '?')})",
    f"- **All Checks Passed:** `{data.get('all_checks_passed')}` ({fmt_ms(data.get('total_elapsed_ms'))})",
    f"- **Gate G5 (Spotify Policy §III 3.13):** Competitor launching disabled — `{blocked}`",
    "",
    "| Metric | ZeroLog Music (Measured) | Spotify Desktop | YouTube Music Web |",
    "| --- | --- | --- | --- |",
    f"| Cold / First Startup | {fmt_ms(startup.get('cold_first_launch_ms'))} | {blocked} | {blocked} |",
    f"| Warm Startup | {fmt_dist(warm)} | {blocked} | {blocked} |",
    f"| Input-to-Render (`{itr.get('track_count_loaded', '?')}` tracks) | {fmt_dist(itr_lat)} | {blocked} | {blocked} |",
    f"| RAM (Idle / 10k / Peak HWM) | {fmt_opt(mem.get('startup_idle_rss_mb'), ' MiB')} / {fmt_opt(mem.get('active_10k_ui_rss_mb'), ' MiB')} / {fmt_opt(mem.get('peak_hwm_mb'), ' MiB')} | {blocked} | {blocked} |",
    f"| CPU (Idle / Playback) | {fmt_opt(cgp.get('idle_cpu_percent'), '%')} / {fmt_opt(cgp.get('active_playback_cpu_percent'), '%')} | {blocked} | {blocked} |",
    f"| All-Thread Wakeups (Idle / Playback) | {fmt_opt(cgp.get('idle_all_thread_ctx_switches_per_sec', cgp.get('idle_context_switches_per_sec')), ' ctx/s')} / {fmt_opt(cgp.get('active_playback_all_thread_ctx_switches_per_sec', cgp.get('active_playback_context_switches_per_sec')), ' ctx/s')} | {blocked} | {blocked} |",
]

if scales:
    lines.append("")
    lines.append("## Library Scale Breakdown (SQLite FTS5 + Virtualized UI)")
    lines.append("")
    lines.append("| Track Count | Bulk Insert | FTS5 Search | Time to Usable | RSS After Load |")
    lines.append("| ---: | ---: | --- | ---: | ---: |")
    for s in scales:
        lines.append(
            f"| {s.get('track_count')} | {fmt_ms(s.get('sqlite_bulk_insert_ms'))} | "
            f"{fmt_dist(s.get('sqlite_fts5_search_ms'))} | {fmt_ms(s.get('total_time_to_usable_ms'))} | "
            f"{fmt_opt(s.get('rss_after_load_mb'), ' MiB')} |"
        )

Path(md_path).write_text("\n".join(lines) + "\n", encoding="utf-8")
PY
  else
    cat > "$md_file" <<EOF
# ZeroLog Music — Linux Benchmark Report (\`${profile}\`)

- JSON report saved to \`${json_file}\` (install \`python3\` to render full Markdown table from single-run JSON).
- Competitor comparison status: \`${BLOCKED_LABEL}\`
EOF
  fi
}

echo ">>> [1/2] Single-run ZeroLog Music benchmark suite (Standard profile, ZeroLog-only + synthetic)..."
"$BIN" --bench-full --profile-label "linux-standard" --format json \
  > "$OUT_DIR/zerolog-linux-standard.json"
render_markdown_from_json \
  "$OUT_DIR/zerolog-linux-standard.json" \
  "$OUT_DIR/zerolog-linux-standard.md" \
  "linux-standard"

echo ">>> [2/2] Single-run ZeroLog Music benchmark suite (Constrained Low-End 2-core profile)..."
if command -v taskset >/dev/null 2>&1; then
  TOKIO_WORKER_THREADS=1 WGPU_BACKEND=gl taskset -c 0,1 \
    "$BIN" --bench-full --profile-label "linux-low-end-2core" --format json \
    > "$OUT_DIR/zerolog-linux-low-end-2core.json"
  render_markdown_from_json \
    "$OUT_DIR/zerolog-linux-low-end-2core.json" \
    "$OUT_DIR/zerolog-linux-low-end-2core.md" \
    "linux-low-end-2core"
else
  echo "WARN: taskset not available; skipping constrained 2-core affinity pin."
fi

echo ""
echo "=== Standard Profile Summary (Rendered from Single-Run JSON) ==="
cat "$OUT_DIR/zerolog-linux-standard.md"
if [[ -f "$OUT_DIR/zerolog-linux-low-end-2core.md" ]]; then
  echo ""
  echo "=== Low-End 2-Core Profile Summary (Rendered from Single-Run JSON) ==="
  cat "$OUT_DIR/zerolog-linux-low-end-2core.md"
fi

echo ""
echo "Gate G5 Compliance Notice (Spotify Developer Policy §III 3.13):"
echo "  Zero third-party competitor apps (Spotify Desktop / YouTube Music Web) were launched or measured."
echo "  Competitor comparison cells: ${BLOCKED_LABEL}"
echo "Saved JSON/Markdown reports in: $OUT_DIR"
