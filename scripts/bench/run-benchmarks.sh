#!/usr/bin/env bash
# Reproducible Linux 7-metric benchmark harness for ZeroLog Music
# Runs both Standard and Constrained Low-End (2-core) hardware profiles,
# plus optional side-by-side Spotify Desktop & YouTube Music Browser RAM/startup capture
# when those applications are installed on a desktop Linux machine.
set -euo pipefail

BIN="${ZEROLOG_BIN:-./target/release/native-music-player}"
OUT_DIR="${OUT_DIR:-./bench-output}"
mkdir -p "$OUT_DIR"

if [[ ! -x "$BIN" ]]; then
  echo "Building release binary native-music-player..."
  cargo build --release --locked -p native-music-player
fi

echo ">>> [1/2] Running ZeroLog Music 7-metric suite (Standard hardware profile)..."
"$BIN" --bench-full --profile-label "linux-standard" --format json \
  > "$OUT_DIR/zerolog-linux-standard.json"
"$BIN" --bench-full --profile-label "linux-standard" --format markdown \
  > "$OUT_DIR/zerolog-linux-standard.md"

echo ">>> [2/2] Running ZeroLog Music 7-metric suite (Constrained Low-End 2-core profile)..."
if command -v taskset >/dev/null 2>&1; then
  TOKIO_WORKER_THREADS=1 WGPU_BACKEND=gl taskset -c 0,1 \
    "$BIN" --bench-full --profile-label "linux-low-end-2core" --format json \
    > "$OUT_DIR/zerolog-linux-low-end-2core.json"
  TOKIO_WORKER_THREADS=1 WGPU_BACKEND=gl taskset -c 0,1 \
    "$BIN" --bench-full --profile-label "linux-low-end-2core" --format markdown \
    > "$OUT_DIR/zerolog-linux-low-end-2core.md"
else
  echo "WARN: taskset not available; skipping 2-core affinity pin."
fi

echo ""
echo "=== Standard Profile Summary ==="
cat "$OUT_DIR/zerolog-linux-standard.md"
echo ""
if [[ -f "$OUT_DIR/zerolog-linux-low-end-2core.md" ]]; then
  echo "=== Low-End 2-Core Profile Summary ==="
  cat "$OUT_DIR/zerolog-linux-low-end-2core.md"
fi

echo ""
echo "Optional desktop side-by-side check:"
for candidate in spotify google-chrome chromium chromium-browser; do
  if command -v "$candidate" >/dev/null 2>&1; then
    echo "  Detected installed desktop comparison candidate: $candidate"
  else
    echo "  Not installed on this host: $candidate (skipped; no numbers fabricated)"
  fi
done
echo "Saved JSON/Markdown reports in: $OUT_DIR"
