# Procedural Studio Platter Renderer (Blender 4.x)

This directory contains `render_studio_platter.py`, a standalone, MIT-licensed Blender 4.x Python (`bpy`) script that procedurally builds and renders the ZeroLog Native Music Player studio turntable visual asset.

---

## Why the Companion Web App Uses Canvas 3D by Default

The companion project website (`web/`) ships an **interactive, real-time Web Audio-synced Canvas 3D studio platter animation** out of the box rather than bundling a pre-rendered 10-20 MB video loop into Git or the static web bundle:

- **Zero heavy video payload:** avoids shipping multi-megabyte MP4/WebM blobs on initial page load.
- **Live audio reactivity:** platter rotation speed, tonearm state, and groove highlights respond immediately to playback state and Web Audio analysis.
- **Reduced-motion respectful:** pauses automatically when `prefers-reduced-motion: reduce` is active.

Whenever you have a workstation with Blender 4.x installed and want a photorealistic Cycles/EEVEE Next render for offline marketing, documentation, or an optional drop-in video loop, run `render_studio_platter.py` to generate the assets directly into `web/public/assets/motion/`.

---

## Requirements

- **Blender `4.0` or newer** (tested against Blender 4.x Principled BSDF sockets, `AgX` color management, Cycles OpenImageDenoise, and `BLENDER_EEVEE_NEXT` in Blender 4.2+).
- Optional: `ffmpeg` (only needed if you choose `--format PNG_SEQUENCE` and prefer custom two-pass VP9/AV1 compression).

---

## Render Commands

Run from the repository root (`native-music-player/`):

```bash
# Default: Cycles (64 samples, 1280x720, 60 FPS, 6.0s = 360 frames),
# outputs poster PNG + PNG sequence + WebM loop into web/public/assets/motion/
blender --background --python scripts/blender/render_studio_platter.py
```

### Common Options (Pass After `--`)

```bash
# Fast poster-only preview frame (studio-platter-poster.png)
blender --background --python scripts/blender/render_studio_platter.py -- \
  --poster-only --samples 64

# Faster EEVEE Next loop render directly to WebM + poster
blender --background --python scripts/blender/render_studio_platter.py -- \
  --engine EEVEE --samples 32 --format WEBM

# High-resolution 1920x1080 Cycles render + save editable .blend project file
blender --background --python scripts/blender/render_studio_platter.py -- \
  --engine CYCLES --samples 128 --resolution 1920x1080 --format BOTH \
  --save-blend scripts/blender/studio_platter.blend
```

### CLI Flags

| Flag | Default | Description |
|---|---|---|
| `--engine` | `CYCLES` | `CYCLES` (highest micro-groove fidelity, auto GPU/CPU + OIDN) or `EEVEE` (EEVEE Next). |
| `--samples` | `64` | Samples per frame. |
| `--fps` | `60` | Frame rate (`60` FPS for smooth rotation). |
| `--duration` | `6.0` | Loop duration in seconds (`360` frames at `60` FPS). |
| `--platter-turns` | `2` | Integer revolutions per loop so frame `360` wraps seamlessly into frame `1`. |
| `--resolution` | `1280x720` | Output `WIDTHxHEIGHT`. |
| `--format` | `BOTH` | `WEBM`, `PNG_SEQUENCE`, or `BOTH` (poster PNG is always generated). |
| `--output-dir` | `web/public/assets/motion` | Target output directory. |
| `--poster-only` | `false` | Render only `studio-platter-poster.png` and exit. |
| `--save-blend` | *(none)* | Optional path to save the procedural `.blend` file for manual inspection. |

---

## Scene & Animation Summary

- **Turntable Plinth & Platter:** Matte-obsidian anodized deck with chamfered bevels, aluminum trim seam, four elastomer/aluminum isolation feet, speed dial, recessed emerald status LED, heavy chamfered obsidian platter, brushed-aluminum sub-rim, center label with emerald accent ring, and brushed-aluminum stabilizer puck.
- **Concentric Micro-Groove Shader:** Procedural radial-distance sine waves and track-band modulation driving `ShaderNodeBump` normals and radial `Anisotropic` Principled BSDF reflections so studio rim lights form realistic radial bow-tie highlights across the vinyl grooves.
- **Brushed-Aluminum Tonearm:** Precision gimbal pillar, matte collar, brushed-aluminum arm tube (stretched-noise grain + anisotropy), rear counterweight with tracking ring, angled matte-obsidian headshell, cartridge, and finger lift.
- **3-Point Studio Rim Lighting:** Warm-white softbox key light (`#FFEDD6`), subtle ZeroLog emerald strip rim light (`#1FF09E`), and cool-neutral back-left separation fill against a near-black obsidian studio cyclorama (`AgX` color transform).
- **Seamless 360-Degree Loop:** Keyframes span frame `1` (`0 rad`) to frame `361` (`2*pi` camera orbit and integer platter turns) with `LINEAR` interpolation while rendering frames `1..360`, avoiding any duplicate boundary frame.

---

## Dropping Rendered Assets into `web/public/assets/motion/`

Running the script populates:

```text
web/public/assets/motion/
├── studio-platter-poster.png          # Static poster image
├── studio-platter-loop.webm           # 6-second 60 FPS seamless VP9 WebM loop
└── frames/
    └── studio-platter-0001.png ...    # Optional PNG sequence (do not commit raw frames)
```

To re-encode the PNG sequence into a compact, web-optimized VP9 WebM loop (typically `< 2.5 MB` at `1280x720`) before dropping it into `web/public/assets/motion/`:

```bash
ffmpeg -y -framerate 60 -i web/public/assets/motion/frames/studio-platter-%04d.png \
  -c:v libvpx-vp9 -b:v 0 -crf 30 -pix_fmt yuv420p -row-mt 1 -an \
  web/public/assets/motion/studio-platter-loop.webm
```
