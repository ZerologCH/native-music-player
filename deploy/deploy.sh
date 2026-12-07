#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 ZeroLog (https://zerolog.ch)
# Atomic static release deployer for ZeroLog Native Music Player
# Hard boundary enforcement: NEVER deploys to WDC-SSD, teamspace-vmstore, or touches MDL-VMs.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="${ROOT_DIR}/web/dist"
RELEASE_SHA="${RELEASE_SHA:-$(git -C "${ROOT_DIR}" rev-parse --short=12 HEAD 2>/dev/null || date -u +%Y%m%d%H%M%S)}"

if [[ ! -f "${DIST_DIR}/index.html" || ! -f "${DIST_DIR}/status.json" ]]; then
  echo "ERROR: Built web/dist bundle not found. Run build first." >&2
  exit 1
fi

MODE="${DEPLOY_MODE:-cloudflare-pages}"

case "${MODE}" in
  cloudflare-pages)
    if ! command -v wrangler >/dev/null 2>&1; then
      echo "ERROR: wrangler not found in PATH." >&2
      exit 1
    fi
    cp "${ROOT_DIR}/deploy/_headers" "${DIST_DIR}/_headers"
    wrangler pages deploy "${DIST_DIR}" \
      --project-name="${CF_PAGES_PROJECT:-zerolog-music-player}" \
      --branch="${CF_PAGES_BRANCH:-main}" \
      --commit-hash="${RELEASE_SHA}"
    ;;

  ssh-origin)
    : "${DEPLOY_HOST:?Set DEPLOY_HOST (e.g. non-WDC Proxmox static origin host)}"
    REMOTE_BASE="${REMOTE_BASE:-/srv/native-music-player}"

    # Strict input validation to prevent remote shell injection or path traversal
    if [[ ! "${DEPLOY_HOST}" =~ ^[A-Za-z0-9._@-]+$ || "${DEPLOY_HOST}" == -* ]]; then
      echo "ERROR: Invalid DEPLOY_HOST '${DEPLOY_HOST}'." >&2
      exit 1
    fi
    if [[ ! "${REMOTE_BASE}" =~ ^/[A-Za-z0-9._/-]+$ || "${REMOTE_BASE}" == "/" || "${REMOTE_BASE}" == *".."* || "${REMOTE_BASE}" == *"//"* ]]; then
      echo "ERROR: Invalid REMOTE_BASE '${REMOTE_BASE}'." >&2
      exit 1
    fi
    if [[ ! "${RELEASE_SHA}" =~ ^[A-Za-z0-9._-]+$ || "${RELEASE_SHA}" == "." || "${RELEASE_SHA}" == ".." || "${RELEASE_SHA}" == -* ]]; then
      echo "ERROR: Invalid RELEASE_SHA '${RELEASE_SHA}'." >&2
      exit 1
    fi

    # Fail-closed storage safety check & exclusive release directory creation
    ssh -o BatchMode=yes -- "${DEPLOY_HOST}" sh -s -- "${REMOTE_BASE}" "${RELEASE_SHA}" <<'REMOTE_PRECHECK_EOF'
set -eu
remote_base="$1"
release_sha="$2"
releases_dir="${remote_base}/releases"
remote_rel="${releases_dir}/${release_sha}"

check_no_symlinks_in_path() {
  rest="${1#/}"
  cur=""
  while [ -n "$rest" ]; do
    case "$rest" in
      */*)
        seg="${rest%%/*}"
        rest="${rest#*/}"
        ;;
      *)
        seg="$rest"
        rest=""
        ;;
    esac
    [ -z "$seg" ] && continue
    cur="${cur}/${seg}"
    if [ -L "$cur" ]; then
      echo "ABORT: Symlink found in deploy path: $cur" >&2
      exit 97
    fi
  done
}

check_storage_target() {
  target="$1"
  check_no_symlinks_in_path "$target"
  check_path="$target"
  while [ ! -e "$check_path" ] && [ ! -L "$check_path" ] && [ "$check_path" != "/" ]; do
    check_path="$(dirname "$check_path")"
  done
  if [ -L "$check_path" ]; then
    echo "ABORT: Symlink found in deploy write path: $check_path" >&2
    exit 97
  fi
  df_out="$(df -P -T "$check_path")" || {
    echo "ABORT: Unable to determine storage mount for $check_path" >&2
    exit 98
  }
  df_rows="$(printf '%s\n' "$df_out" | awk 'NR > 1 && NF >= 7')"
  row_count="$(printf '%s\n' "$df_rows" | awk 'NF { c++ } END { print c + 0 }')"
  if [ "$row_count" -ne 1 ]; then
    echo "ABORT: Expected exactly 1 df filesystem record for $check_path (got $row_count)" >&2
    exit 98
  fi
  if printf '%s\n' "$df_rows" | grep -Eqi 'wdc-ssd|teamspace-vmstore|mdl-vms'; then
    echo "ABORT: Target path resides on forbidden storage (wdc-ssd/teamspace-vmstore/mdl-vms)!" >&2
    exit 99
  fi
}

check_no_symlinks_in_path "$remote_rel"

if [ -e "$remote_rel" ]; then
  echo "ABORT: Release directory already exists (exclusive release required): $remote_rel" >&2
  exit 96
fi

check_storage_target "$remote_base"
check_storage_target "$remote_rel"

mkdir -p "$releases_dir"
check_no_symlinks_in_path "$releases_dir"
for p in "$remote_base" "$releases_dir"; do
  if [ ! -d "$p" ] || [ -L "$p" ]; then
    echo "ABORT: Release parent is not a real directory: $p" >&2
    exit 97
  fi
done

# Atomic exclusive directory creation (fails if path exists or races)
mkdir "$remote_rel"
check_storage_target "$remote_base"
check_storage_target "$remote_rel"
REMOTE_PRECHECK_EOF

    # Re-verify target directory & storage mount immediately before extracting upload (remote single-quoted sh -c preserves stdin for tar)
    tar -C "${DIST_DIR}" -czf - . | ssh -o BatchMode=yes -- "${DEPLOY_HOST}" \
      'sh -c '\''set -eu
remote_base="$1"
release_sha="$2"
releases_dir="${remote_base}/releases"
remote_rel="${releases_dir}/${release_sha}"

rest="${remote_rel#/}"
cur=""
while [ -n "$rest" ]; do
  case "$rest" in
    */*)
      seg="${rest%%/*}"
      rest="${rest#*/}"
      ;;
    *)
      seg="$rest"
      rest=""
      ;;
  esac
  [ -z "$seg" ] && continue
  cur="${cur}/${seg}"
  if [ -L "$cur" ]; then
    echo "ABORT: Symlink found in upload path: $cur" >&2
    exit 97
  fi
done

for p in "$remote_base" "$releases_dir" "$remote_rel"; do
  if [ ! -d "$p" ] || [ -L "$p" ]; then
    echo "ABORT: Upload target path invalid or symlink: $p" >&2
    exit 97
  fi
done

for target_path in "$remote_base" "$remote_rel"; do
  df_out="$(df -P -T "$target_path")" || {
    echo "ABORT: Unable to determine storage mount for $target_path" >&2
    exit 98
  }
  df_rows="$(printf "%s\n" "$df_out" | awk "NR > 1 && NF >= 7")"
  row_count="$(printf "%s\n" "$df_rows" | awk "NF { c++ } END { print c + 0 }")"
  if [ "$row_count" -ne 1 ]; then
    echo "ABORT: Expected exactly 1 df filesystem record for $target_path (got $row_count)" >&2
    exit 98
  fi
  if printf "%s\n" "$df_rows" | grep -Eqi "wdc-ssd|teamspace-vmstore|mdl-vms"; then
    echo "ABORT: Upload target resides on forbidden storage ($target_path)!" >&2
    exit 99
  fi
done

tar -xzf - -C "$remote_rel"
'\'' --' "'${REMOTE_BASE}'" "'${RELEASE_SHA}'"

    # Re-verify storage mount & real directories before atomic symlink switch
    ssh -o BatchMode=yes -- "${DEPLOY_HOST}" sh -s -- "${REMOTE_BASE}" "${RELEASE_SHA}" <<'REMOTE_SWAP_EOF'
set -eu
remote_base="$1"
release_sha="$2"
releases_dir="${remote_base}/releases"
remote_rel="${releases_dir}/${release_sha}"

check_no_symlinks_in_path() {
  rest="${1#/}"
  cur=""
  while [ -n "$rest" ]; do
    case "$rest" in
      */*)
        seg="${rest%%/*}"
        rest="${rest#*/}"
        ;;
      *)
        seg="$rest"
        rest=""
        ;;
    esac
    [ -z "$seg" ] && continue
    cur="${cur}/${seg}"
    if [ -L "$cur" ]; then
      echo "ABORT: Symlink found in swap path: $cur" >&2
      exit 97
    fi
  done
}

check_no_symlinks_in_path "$remote_rel"

for p in "$remote_base" "$releases_dir" "$remote_rel"; do
  if [ ! -d "$p" ] || [ -L "$p" ]; then
    echo "ABORT: Swap target path invalid or symlink: $p" >&2
    exit 97
  fi
done

for target_path in "$remote_base" "$remote_rel"; do
  df_out="$(df -P -T "$target_path")" || {
    echo "ABORT: Unable to determine storage mount for $target_path" >&2
    exit 98
  }
  df_rows="$(printf '%s\n' "$df_out" | awk 'NR > 1 && NF >= 7')"
  row_count="$(printf '%s\n' "$df_rows" | awk 'NF { c++ } END { print c + 0 }')"
  if [ "$row_count" -ne 1 ]; then
    echo "ABORT: Expected exactly 1 df filesystem record for $target_path (got $row_count)" >&2
    exit 98
  fi
  if printf '%s\n' "$df_rows" | grep -Eqi 'wdc-ssd|teamspace-vmstore|mdl-vms'; then
    echo "ABORT: Swap target resides on forbidden storage ($target_path)!" >&2
    exit 99
  fi
done

ln -sfn "$remote_rel" "${remote_base}/current.next"
mv -Tf "${remote_base}/current.next" "${remote_base}/current"
sudo systemctl reload caddy || true
REMOTE_SWAP_EOF

    echo "Deployed release ${RELEASE_SHA} atomically to ${DEPLOY_HOST}:${REMOTE_BASE}/current"
    ;;

  *)
    echo "ERROR: Unknown DEPLOY_MODE='${MODE}' (use cloudflare-pages or ssh-origin)." >&2
    exit 1
    ;;
esac
