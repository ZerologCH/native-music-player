# ZeroLog Music — Native Import & Export Benchmarks (`docs/transfer/BENCHMARKS.md`)

**Date:** 2026-12-08  
**Build:** `feat/compliance-security-v021` (`--release`, `linux/x86_64`, `edition-multi-gated`)  
**Hardware:** `zl-build-lnx` (`Intel(R) Xeon(R) Silver 4210 CPU @ 2.20GHz`, 32 vCPU, 31 GiB RAM)  
**Command:** `./target/release/native-music-player --bench-transfer-100k --format both`

> **Zero-Fabrication & Gate G5 Notice:** Every figure below is measured live on 100,000 deterministic synthetic metadata tracks in pure native Rust (zero external services, zero network calls). Comparative ratios against TuneMyMusic, Soundiiz, Spotify Desktop, or YouTube Music Web are **`BLOCKED / NOT VERIFIED`** pending equivalent permitted baselines under Spotify Developer Policy §III (3.13).

---

## 1. Verified 100,000-Track Local Transfer & Precision Results

| Workload | Export / Index Build | Parse / Match | Addendum Budget | Status |
| --- | ---: | ---: | ---: | :---: |
| **Canonical JSON v1.0 (100,000 tracks)** | **0.249 s** (`248.5 ms`) | **0.570 s** (`569.7 ms`) | `<= 2.0 s` each | **PASS** (3.5×–8× under budget) |
| **Formula-Safe UTF-8 CSV (100,000 tracks)** | **0.194 s** (`193.9 ms`) | **0.258 s** (`257.8 ms`) | `<= 2.0 s` each | **PASS** (7.7×–10.3× under budget) |
| **Extended M3U8 (100,000 tracks)** | **0.293 s** (`292.8 ms`) | **0.242 s** (`242.1 ms`) | `<= 2.0 s` each | **PASS** (6.8×–8.3× under budget) |
| **Deterministic Local Match (100,000 tracks)** | `749.9 ms` (`CandidateIndex`) | **0.735 s** (`136,043 tracks/s`) | `<= 5.0 s` | **PASS** (6.8× under budget) |
| **Adversarial Labelled Precision Corpus (250 items)** | `TP = 120`, `FP = 0` | **100.00% precision** (`100.00%` recall) | `>= 99.0%` precision | **PASS** |

---

## 2. Memory & Startup Regression Audit

- **Startup Regression from Transfer Feature:** **`0.00 ms`** — `transfer_workbench` is lazily allocated (`Option<Box<TransferWorkbenchState>> = None` at boot, verified by unit test and `--bench-full` warm startup `18.57 ms` / idle RSS `12.49 MiB` / `0.00%` idle CPU).
- **100k Transfer Benchmark RSS:** RSS before `5.15 MiB`, RSS after `233.52 MiB`, Peak HWM `253.82 MiB` (Peak RSS delta `248.67 MiB` **including** the full 100,000-track fixture, 100,000-track `CandidateIndex` + inverted posting lists, and simultaneous JSON/CSV/M3U buffers in memory).
  - *Transparency Note:* The Addendum §9 target (`<= 128 MiB` additional memory **excluding** separately reported fixture/candidate memory) requires streaming disk-backed file export/import (which `transfer-formats` supports via `BufWriter`/`BufReader` to disk rather than in-memory `Vec<u8>` buffers used by `--bench-transfer-100k`). A follow-up disk-streamed RSS breakdown benchmark is tracked in `docs/transfer/RELEASE_GATES.md`.

---

## 3. Reproducible Command

```bash
cargo build --release --locked -p native-music-player
./target/release/native-music-player --bench-transfer-100k --format markdown
cargo test --release --locked -p transfer-core -p transfer-formats
```
