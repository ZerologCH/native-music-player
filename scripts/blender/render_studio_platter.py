#!/usr/bin/env python3
"""
ZeroLog Native Music Player — Procedural Studio Turntable Platter Renderer (Blender 4.x)

License: MIT (ZeroLog Public Good)

Builds a minimalist, photorealistic matte-obsidian turntable platter with:
  - Chamfered dark-anodized plinth, elastomer isolation feet, and recessed platter well
  - Matte-obsidian heavy platter with machined strobe/knurl edge ring
  - Audiophile disc with procedural concentric micro-groove normal rings and radial anisotropy
  - Precision machined brushed-aluminum tonearm, gimbal pivot tower, counterweight, and headshell
  - Subtle emerald and warm-white 3-point studio rim lighting
  - Seamless 360-degree 6-second 60 FPS looping turntable + camera orbit animation

Outputs (default: <repo>/web/public/assets/motion/):
  - studio-platter-poster.png              (still poster frame)
  - studio-platter-loop.webm               (6s 60 FPS VP9 WebM loop)
  - frames/studio-platter-####.png         (optional PNG frame sequence)

Usage:
  blender --background --python scripts/blender/render_studio_platter.py
  blender --background --python scripts/blender/render_studio_platter.py -- \
      --engine CYCLES --samples 64 --resolution 1280x720 --format BOTH
"""

from __future__ import annotations

import argparse
import math
import os
import sys
from pathlib import Path
from typing import Iterable, Tuple

import bpy
from mathutils import Euler, Vector


# ---------------------------------------------------------------------------
# CLI Parsing (supports arguments passed after Blender's `--` separator)
# ---------------------------------------------------------------------------

def parse_args() -> argparse.Namespace:
    argv = sys.argv
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    else:
        argv = []

    script_dir = Path(__file__).resolve().parent
    default_out = script_dir.parent.parent / "web" / "public" / "assets" / "motion"

    parser = argparse.ArgumentParser(
        description="Render ZeroLog Native Music Player procedural 3D studio platter (Blender 4.x)."
    )
    parser.add_argument(
        "--engine",
        choices=("CYCLES", "EEVEE"),
        default="CYCLES",
        help="Render engine: CYCLES (default, highest micro-groove fidelity) or EEVEE (EEVEE Next).",
    )
    parser.add_argument(
        "--samples",
        type=int,
        default=64,
        help="Render samples per frame (default: 64 for Cycles / EEVEE Next).",
    )
    parser.add_argument(
        "--fps",
        type=int,
        default=60,
        help="Animation frame rate (default: 60).",
    )
    parser.add_argument(
        "--duration",
        type=float,
        default=6.0,
        help="Loop duration in seconds (default: 6.0 -> 360 frames at 60 FPS).",
    )
    parser.add_argument(
        "--platter-turns",
        type=int,
        default=2,
        help="Integer full platter revolutions per loop for seamless rotation (default: 2).",
    )
    parser.add_argument(
        "--resolution",
        default="1280x720",
        help="Output resolution formatted as WIDTHxHEIGHT (default: 1280x720).",
    )
    parser.add_argument(
        "--format",
        choices=("WEBM", "PNG_SEQUENCE", "BOTH"),
        default="BOTH",
        help="Animation output format in addition to still poster PNG (default: BOTH).",
    )
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=default_out,
        help=f"Output directory (default: {default_out}).",
    )
    parser.add_argument(
        "--poster-only",
        action="store_true",
        help="Render only the still poster frame (studio-platter-poster.png) and skip animation.",
    )
    parser.add_argument(
        "--save-blend",
        type=Path,
        default=None,
        help="Optional path to save the generated procedural .blend scene file.",
    )
    return parser.parse_args(argv)


def parse_resolution(spec: str) -> Tuple[int, int]:
    parts = spec.lower().split("x")
    if len(parts) != 2:
        raise ValueError(f"Invalid --resolution '{spec}'; expected WIDTHxHEIGHT (e.g. 1280x720).")
    width, height = int(parts[0]), int(parts[1])
    if width < 64 or height < 64:
        raise ValueError("Resolution dimensions must be >= 64 pixels.")
    return width, height


# ---------------------------------------------------------------------------
# Blender 4.x Compatibility Helpers
# ---------------------------------------------------------------------------

def set_socket(node: bpy.types.Node, name: str, value) -> None:
    """Safely assign a shader node input by name (Blender 4.x Principled BSDF aware)."""
    sock = node.inputs.get(name)
    if sock is not None:
        sock.default_value = value


def set_linear_fcurves(obj: bpy.types.Object) -> None:
    """Force LINEAR interpolation on all animation F-curves (supports Blender 4.0-4.4+)."""
    ad = obj.animation_data
    if not ad or not ad.action:
        return
    action = ad.action

    fcurves = []
    if hasattr(action, "fcurves") and action.fcurves:
        fcurves.extend(action.fcurves)
    # Blender 4.4+ layered/slotted actions compatibility
    if hasattr(action, "layers"):
        for layer in action.layers:
            for strip in getattr(layer, "strips", ()):
                for bag in getattr(strip, "channelbags", ()):
                    fcurves.extend(getattr(bag, "fcurves", ()))

    for fc in fcurves:
        for kp in fc.keyframe_points:
            kp.interpolation = "LINEAR"


def smooth_shade(obj: bpy.types.Object, angle_deg: float = 35.0) -> None:
    """Apply smooth shading without relying on deprecated mesh.use_auto_smooth (removed in 4.1)."""
    mesh = obj.data
    if not isinstance(mesh, bpy.types.Mesh):
        return
    for poly in mesh.polygons:
        poly.use_smooth = True
    # Add Edge Split or Weighted Normal modifier for crisp machined edges in Blender 4.x
    mod = obj.modifiers.new(name="EdgeSplit", type="EDGE_SPLIT")
    mod.split_angle = math.radians(angle_deg)
    mod.use_edge_angle = True


def add_bevel(obj: bpy.types.Object, width: float = 0.0025, segments: int = 3) -> None:
    mod = obj.modifiers.new(name="Bevel", type="BEVEL")
    mod.width = width
    mod.segments = segments
    mod.limit_method = "ANGLE"
    mod.angle_limit = math.radians(32.0)


def link_to_collection(obj: bpy.types.Object, collection: bpy.types.Collection) -> None:
    for col in list(obj.users_collection):
        col.objects.unlink(obj)
    collection.objects.link(obj)


# ---------------------------------------------------------------------------
# Scene Initialization & Color Management
# ---------------------------------------------------------------------------

def reset_scene() -> Tuple[bpy.types.Scene, bpy.types.Collection]:
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    studio_col = bpy.data.collections.new("ZeroLogStudioPlatter")
    scene.collection.children.link(studio_col)
    return scene, studio_col


def configure_world(scene: bpy.types.Scene) -> None:
    world = bpy.data.worlds.new("StudioObsidianWorld")
    scene.world = world
    world.use_nodes = True
    nt = world.node_tree
    nt.nodes.clear()

    bg = nt.nodes.new("ShaderNodeBackground")
    bg.inputs["Color"].default_value = (0.007, 0.009, 0.012, 1.0)
    bg.inputs["Strength"].default_value = 0.22

    out = nt.nodes.new("ShaderNodeOutputWorld")
    nt.links.new(bg.outputs["Background"], out.inputs["Surface"])


def configure_render_engine(
    scene: bpy.types.Scene,
    engine_choice: str,
    samples: int,
    width: int,
    height: int,
    fps: int,
    total_frames: int,
) -> None:
    render = scene.render
    render.resolution_x = width
    render.resolution_y = height
    render.resolution_percentage = 100
    render.fps = fps
    render.fps_base = 1.0
    render.film_transparent = False
    render.use_persistent_data = True

    scene.frame_start = 1
    scene.frame_end = total_frames
    scene.frame_current = 1

    # Color management: AgX in Blender 4.x with safe fallback to Filmic
    view_settings = scene.view_settings
    available_transforms = [
        item.identifier
        for item in view_settings.bl_rna.properties["view_transform"].enum_items
    ]
    if "AgX" in available_transforms:
        view_settings.view_transform = "AgX"
        available_looks = [
            item.identifier for item in view_settings.bl_rna.properties["look"].enum_items
        ]
        if "AgX - Medium High Contrast" in available_looks:
            view_settings.look = "AgX - Medium High Contrast"
        elif "AgX - Punchy" in available_looks:
            view_settings.look = "AgX - Punchy"
    elif "Filmic" in available_transforms:
        view_settings.view_transform = "Filmic"
    view_settings.exposure = 0.15
    view_settings.gamma = 1.0

    available_engines = [
        item.identifier for item in render.bl_rna.properties["engine"].enum_items
    ]

    if engine_choice == "EEVEE":
        if "BLENDER_EEVEE_NEXT" in available_engines:
            render.engine = "BLENDER_EEVEE_NEXT"
        else:
            render.engine = "BLENDER_EEVEE"
        eevee = scene.eevee
        if hasattr(eevee, "taa_render_samples"):
            eevee.taa_render_samples = max(16, samples)
        if hasattr(eevee, "use_raytracing"):
            eevee.use_raytracing = True
    else:
        render.engine = "CYCLES"
        cycles = scene.cycles
        cycles.samples = max(16, samples)
        cycles.use_adaptive_sampling = True
        cycles.adaptive_threshold = 0.015
        cycles.use_denoising = True
        if hasattr(cycles, "denoiser"):
            try:
                cycles.denoiser = "OPENIMAGEDENOISE"
            except TypeError:
                pass
        cycles.max_bounces = 8
        cycles.diffuse_bounces = 3
        cycles.glossy_bounces = 4
        cycles.transmission_bounces = 2
        cycles.transparent_max_bounces = 4

        # Prefer GPU if Blender exposes an active Cycles compute device; fall back to CPU safely
        cycles.device = "CPU"
        try:
            prefs = bpy.context.preferences.addons["cycles"].preferences
            for backend in ("OPTIX", "CUDA", "HIP", "ONEAPI", "METAL"):
                try:
                    prefs.compute_device_type = backend
                    prefs.get_devices()
                    gpu_devices = [d for d in prefs.devices if d.type != "CPU"]
                    if gpu_devices:
                        for d in prefs.devices:
                            d.use = d.type != "CPU"
                        cycles.device = "GPU"
                        break
                except Exception:
                    continue
        except Exception:
            cycles.device = "CPU"


# ---------------------------------------------------------------------------
# Procedural Materials (Blender 4.x Principled BSDF)
# ---------------------------------------------------------------------------

def make_matte_obsidian_material(name: str, base_val: float = 0.018, roughness: float = 0.34) -> bpy.types.Material:
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    set_socket(bsdf, "Base Color", (base_val, base_val * 1.06, base_val * 1.14, 1.0))
    set_socket(bsdf, "Metallic", 0.18)
    set_socket(bsdf, "Roughness", roughness)
    set_socket(bsdf, "Specular IOR Level", 0.55)
    set_socket(bsdf, "Coat Weight", 0.22)
    set_socket(bsdf, "Coat Roughness", 0.18)

    # Subtle micro-bead blasted anodized texture
    tex_coord = nt.nodes.new("ShaderNodeTexCoord")
    noise = nt.nodes.new("ShaderNodeTexNoise")
    noise.inputs["Scale"].default_value = 420.0
    noise.inputs["Detail"].default_value = 6.0
    noise.inputs["Roughness"].default_value = 0.55

    bump = nt.nodes.new("ShaderNodeBump")
    bump.inputs["Strength"].default_value = 0.035
    bump.inputs["Distance"].default_value = 0.0005

    nt.links.new(tex_coord.outputs["Object"], noise.inputs["Vector"])
    nt.links.new(noise.outputs["Fac"], bump.inputs["Height"])
    nt.links.new(bump.outputs["Normal"], bsdf.inputs["Normal"])
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])
    return mat


def make_vinyl_microgroove_material() -> bpy.types.Material:
    """
    Obsidian audiophile disc with concentric procedural micro-groove normal rings,
    track-gap modulation bands, and subtle radial anisotropic sheen.
    """
    mat = bpy.data.materials.new("Mat_VinylMicroGroove")
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    set_socket(bsdf, "Base Color", (0.010, 0.011, 0.013, 1.0))
    set_socket(bsdf, "Metallic", 0.08)
    set_socket(bsdf, "Specular IOR Level", 0.65)
    set_socket(bsdf, "Coat Weight", 0.55)
    set_socket(bsdf, "Coat Roughness", 0.09)
    set_socket(bsdf, "Anisotropic", 0.72)
    set_socket(bsdf, "Anisotropic Rotation", 0.25)

    # Radial distance in XY object space: r = length(P * (1, 1, 0))
    tex_coord = nt.nodes.new("ShaderNodeTexCoord")
    vec_xy = nt.nodes.new("ShaderNodeVectorMath")
    vec_xy.operation = "MULTIPLY"
    vec_xy.inputs[1].default_value = (1.0, 1.0, 0.0)

    radial_len = nt.nodes.new("ShaderNodeVectorMath")
    radial_len.operation = "LENGTH"

    # High-frequency concentric micro-grooves: sin(r * 2600.0)
    freq_mul = nt.nodes.new("ShaderNodeMath")
    freq_mul.operation = "MULTIPLY"
    freq_mul.inputs[1].default_value = 2600.0

    groove_sin = nt.nodes.new("ShaderNodeMath")
    groove_sin.operation = "SINE"

    # Secondary harmonic groove modulation for realistic track-band shimmer
    band_mul = nt.nodes.new("ShaderNodeMath")
    band_mul.operation = "MULTIPLY"
    band_mul.inputs[1].default_value = 95.0

    band_sin = nt.nodes.new("ShaderNodeMath")
    band_sin.operation = "SINE"

    band_remap = nt.nodes.new("ShaderNodeMapRange")
    band_remap.inputs["From Min"].default_value = -1.0
    band_remap.inputs["From Max"].default_value = 1.0
    band_remap.inputs["To Min"].default_value = 0.45
    band_remap.inputs["To Max"].default_value = 1.0

    # Combine micro-grooves with band envelope
    groove_height = nt.nodes.new("ShaderNodeMath")
    groove_height.operation = "MULTIPLY"

    # Roughness variation across track bands (0.14 - 0.23)
    rough_remap = nt.nodes.new("ShaderNodeMapRange")
    rough_remap.inputs["From Min"].default_value = 0.45
    rough_remap.inputs["From Max"].default_value = 1.0
    rough_remap.inputs["To Min"].default_value = 0.13
    rough_remap.inputs["To Max"].default_value = 0.24

    # Tangent orientation for radial brushed/grooved anisotropy
    tangent = nt.nodes.new("ShaderNodeTangent")
    tangent.direction_type = "RADIAL"
    tangent.axis = "Z"

    bump = nt.nodes.new("ShaderNodeBump")
    bump.inputs["Strength"].default_value = 0.28
    bump.inputs["Distance"].default_value = 0.0006

    nt.links.new(tex_coord.outputs["Object"], vec_xy.inputs[0])
    nt.links.new(vec_xy.outputs["Vector"], radial_len.inputs[0])

    nt.links.new(radial_len.outputs["Value"], freq_mul.inputs[0])
    nt.links.new(freq_mul.outputs["Value"], groove_sin.inputs[0])

    nt.links.new(radial_len.outputs["Value"], band_mul.inputs[0])
    nt.links.new(band_mul.outputs["Value"], band_sin.inputs[0])
    nt.links.new(band_sin.outputs["Value"], band_remap.inputs["Value"])

    nt.links.new(groove_sin.outputs["Value"], groove_height.inputs[0])
    nt.links.new(band_remap.outputs["Result"], groove_height.inputs[1])

    nt.links.new(groove_height.outputs["Value"], bump.inputs["Height"])
    nt.links.new(band_remap.outputs["Result"], rough_remap.inputs["Value"])

    nt.links.new(rough_remap.outputs["Result"], bsdf.inputs["Roughness"])
    nt.links.new(bump.outputs["Normal"], bsdf.inputs["Normal"])
    if bsdf.inputs.get("Tangent") is not None:
        nt.links.new(tangent.outputs["Tangent"], bsdf.inputs["Tangent"])
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])
    return mat


def make_brushed_aluminum_material(name: str = "Mat_BrushedAluminum", tint: Tuple[float, float, float] = (0.76, 0.78, 0.80)) -> bpy.types.Material:
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    set_socket(bsdf, "Base Color", (tint[0], tint[1], tint[2], 1.0))
    set_socket(bsdf, "Metallic", 0.96)
    set_socket(bsdf, "Roughness", 0.22)
    set_socket(bsdf, "Anisotropic", 0.68)
    set_socket(bsdf, "Coat Weight", 0.08)
    set_socket(bsdf, "Coat Roughness", 0.14)

    # Stretched noise for linear machined brushed-aluminum grain
    tex_coord = nt.nodes.new("ShaderNodeTexCoord")
    mapping = nt.nodes.new("ShaderNodeMapping")
    mapping.inputs["Scale"].default_value = (18.0, 260.0, 18.0)

    noise = nt.nodes.new("ShaderNodeTexNoise")
    noise.inputs["Scale"].default_value = 3.5
    noise.inputs["Detail"].default_value = 8.0
    noise.inputs["Roughness"].default_value = 0.65

    rough_map = nt.nodes.new("ShaderNodeMapRange")
    rough_map.inputs["From Min"].default_value = 0.25
    rough_map.inputs["From Max"].default_value = 0.75
    rough_map.inputs["To Min"].default_value = 0.16
    rough_map.inputs["To Max"].default_value = 0.28

    bump = nt.nodes.new("ShaderNodeBump")
    bump.inputs["Strength"].default_value = 0.045
    bump.inputs["Distance"].default_value = 0.0004

    nt.links.new(tex_coord.outputs["Object"], mapping.inputs["Vector"])
    nt.links.new(mapping.outputs["Vector"], noise.inputs["Vector"])
    nt.links.new(noise.outputs["Fac"], rough_map.inputs["Value"])
    nt.links.new(noise.outputs["Fac"], bump.inputs["Height"])
    nt.links.new(rough_map.outputs["Result"], bsdf.inputs["Roughness"])
    nt.links.new(bump.outputs["Normal"], bsdf.inputs["Normal"])
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])
    return mat


def make_emerald_accent_material(name: str = "Mat_EmeraldAccent", emission: float = 3.2) -> bpy.types.Material:
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    set_socket(bsdf, "Base Color", (0.04, 0.52, 0.36, 1.0))
    set_socket(bsdf, "Metallic", 0.2)
    set_socket(bsdf, "Roughness", 0.18)
    set_socket(bsdf, "Emission Color", (0.07, 0.88, 0.56, 1.0))
    set_socket(bsdf, "Emission Strength", emission)

    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])
    return mat


def make_studio_floor_material() -> bpy.types.Material:
    mat = bpy.data.materials.new("Mat_StudioFloor")
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    set_socket(bsdf, "Base Color", (0.011, 0.013, 0.016, 1.0))
    set_socket(bsdf, "Metallic", 0.04)
    set_socket(bsdf, "Roughness", 0.44)
    set_socket(bsdf, "Specular IOR Level", 0.42)

    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])
    return mat


# ---------------------------------------------------------------------------
# Geometry Builders
# ---------------------------------------------------------------------------

def create_cylinder(
    name: str,
    radius: float,
    depth: float,
    location: Tuple[float, float, float],
    collection: bpy.types.Collection,
    material: bpy.types.Material,
    vertices: int = 128,
    bevel_width: float = 0.0012,
    parent: bpy.types.Object | None = None,
) -> bpy.types.Object:
    bpy.ops.mesh.primitive_cylinder_add(
        vertices=vertices,
        radius=radius,
        depth=depth,
        location=location,
    )
    obj = bpy.context.active_object
    obj.name = name
    obj.data.materials.append(material)
    if bevel_width > 0:
        add_bevel(obj, width=bevel_width, segments=3)
    smooth_shade(obj, 35.0)
    link_to_collection(obj, collection)
    if parent is not None:
        obj.parent = parent
    return obj


def create_box(
    name: str,
    size: Tuple[float, float, float],
    location: Tuple[float, float, float],
    collection: bpy.types.Collection,
    material: bpy.types.Material,
    bevel_width: float = 0.004,
    parent: bpy.types.Object | None = None,
) -> bpy.types.Object:
    bpy.ops.mesh.primitive_cube_add(size=1.0, location=location)
    obj = bpy.context.active_object
    obj.name = name
    obj.scale = size
    bpy.ops.object.transform_apply(scale=True)
    obj.data.materials.append(material)
    if bevel_width > 0:
        add_bevel(obj, width=bevel_width, segments=4)
    smooth_shade(obj, 35.0)
    link_to_collection(obj, collection)
    if parent is not None:
        obj.parent = parent
    return obj


def build_turntable_scene(
    collection: bpy.types.Collection,
) -> Tuple[bpy.types.Object, Vector]:
    """
    Build the complete minimalist matte-obsidian turntable & brushed-aluminum tonearm.
    Returns (rotating_platter_pivot, platter_center_world).
    """
    mat_plinth = make_matte_obsidian_material("Mat_ObsidianPlinth", base_val=0.017, roughness=0.32)
    mat_platter = make_matte_obsidian_material("Mat_ObsidianPlatter", base_val=0.022, roughness=0.25)
    mat_elastomer = make_matte_obsidian_material("Mat_ElastomerFoot", base_val=0.012, roughness=0.62)
    mat_vinyl = make_vinyl_microgroove_material()
    mat_label = make_matte_obsidian_material("Mat_CenterLabel", base_val=0.025, roughness=0.52)
    mat_aluminum = make_brushed_aluminum_material("Mat_BrushedAluminum", tint=(0.78, 0.80, 0.83))
    mat_gunmetal = make_brushed_aluminum_material("Mat_MachinedGunmetal", tint=(0.24, 0.26, 0.29))
    mat_emerald_led = make_emerald_accent_material("Mat_EmeraldLED", emission=4.0)
    mat_emerald_ring = make_emerald_accent_material("Mat_EmeraldRing", emission=0.85)
    mat_floor = make_studio_floor_material()

    # Studio seamless dark backdrop floor
    bpy.ops.mesh.primitive_plane_add(size=8.0, location=(0.0, 0.0, 0.0))
    floor = bpy.context.active_object
    floor.name = "StudioFloor"
    floor.data.materials.append(mat_floor)
    link_to_collection(floor, collection)

    # Plinth geometry (440mm x 350mm x 36mm minimalist slab, slightly shifted so platter sits at origin)
    plinth_center = (0.042, 0.0, 0.026)
    plinth = create_box(
        name="TurntablePlinth",
        size=(0.440, 0.350, 0.034),
        location=plinth_center,
        collection=collection,
        material=mat_plinth,
        bevel_width=0.0045,
    )

    # Subtle machined aluminum trim inlay around the lower plinth seam
    create_box(
        name="PlinthAluminumTrim",
        size=(0.4415, 0.3515, 0.0022),
        location=(plinth_center[0], plinth_center[1], 0.013),
        collection=collection,
        material=mat_gunmetal,
        bevel_width=0.0006,
        parent=plinth,
    )

    # Four machined elastomer + aluminum isolation feet
    for idx, (fx, fy) in enumerate((
        (-0.145, -0.140),
        (0.228, -0.140),
        (-0.145, 0.140),
        (0.228, 0.140),
    )):
        create_cylinder(
            name=f"IsolationFoot_{idx + 1}",
            radius=0.022,
            depth=0.010,
            location=(fx, fy, 0.005),
            collection=collection,
            material=mat_elastomer,
            vertices=64,
            bevel_width=0.001,
        )
        create_cylinder(
            name=f"IsolationFootCollar_{idx + 1}",
            radius=0.023,
            depth=0.003,
            location=(fx, fy, 0.0085),
            collection=collection,
            material=mat_aluminum,
            vertices=64,
            bevel_width=0.0005,
        )

    # Subtle recessed emerald power/lock indicator LED on front-left plinth top
    create_cylinder(
        name="StatusLED_Bezel",
        radius=0.0045,
        depth=0.0015,
        location=(-0.155, -0.145, 0.0432),
        collection=collection,
        material=mat_aluminum,
        vertices=48,
        bevel_width=0.0003,
    )
    create_cylinder(
        name="StatusLED_Emitter",
        radius=0.0026,
        depth=0.0018,
        location=(-0.155, -0.145, 0.0434),
        collection=collection,
        material=mat_emerald_led,
        vertices=32,
        bevel_width=0.0002,
    )

    # Precision rotary speed/power dial on front-left deck
    create_cylinder(
        name="SpeedDial",
        radius=0.016,
        depth=0.009,
        location=(-0.142, -0.112, 0.0475),
        collection=collection,
        material=mat_aluminum,
        vertices=72,
        bevel_width=0.001,
    )

    # -----------------------------------------------------------------------
    # Rotating Platter Assembly (Centered at X=0, Y=0 for clean camera orbit)
    # -----------------------------------------------------------------------
    platter_pivot = bpy.data.objects.new("PlatterPivot", None)
    platter_pivot.empty_display_type = "PLAIN_AXES"
    platter_pivot.empty_display_size = 0.05
    platter_pivot.location = (0.0, 0.0, 0.043)
    link_to_collection(platter_pivot, collection)

    # Heavy matte-obsidian main platter (304mm diameter, 22mm thick)
    create_cylinder(
        name="ObsidianPlatter",
        radius=0.152,
        depth=0.022,
        location=(0.0, 0.0, 0.011),
        collection=collection,
        material=mat_platter,
        vertices=160,
        bevel_width=0.0018,
        parent=platter_pivot,
    )

    # Machined brushed-aluminum sub-rim accent ring around platter perimeter
    create_cylinder(
        name="PlatterRimRing",
        radius=0.1528,
        depth=0.0032,
        location=(0.0, 0.0, 0.0045),
        collection=collection,
        material=mat_aluminum,
        vertices=160,
        bevel_width=0.0005,
        parent=platter_pivot,
    )

    # Audiophile vinyl disc with procedural concentric micro-groove normal rings (300mm diameter)
    create_cylinder(
        name="VinylDisc",
        radius=0.1495,
        depth=0.0022,
        location=(0.0, 0.0, 0.0231),
        collection=collection,
        material=mat_vinyl,
        vertices=192,
        bevel_width=0.0004,
        parent=platter_pivot,
    )

    # Minimalist dark center label + thin emerald signature ring
    create_cylinder(
        name="CenterLabel",
        radius=0.050,
        depth=0.0005,
        location=(0.0, 0.0, 0.0244),
        collection=collection,
        material=mat_label,
        vertices=128,
        bevel_width=0.0001,
        parent=platter_pivot,
    )

    bpy.ops.mesh.primitive_torus_add(
        major_radius=0.044,
        minor_radius=0.00065,
        major_segments=128,
        minor_segments=16,
        location=(0.0, 0.0, 0.0247),
    )
    label_ring = bpy.context.active_object
    label_ring.name = "LabelEmeraldRing"
    label_ring.data.materials.append(mat_emerald_ring)
    smooth_shade(label_ring, 45.0)
    link_to_collection(label_ring, collection)
    label_ring.parent = platter_pivot

    # Machined brushed-aluminum record stabilizer puck & center spindle
    create_cylinder(
        name="RecordWeightPuck",
        radius=0.032,
        depth=0.017,
        location=(0.0, 0.0, 0.0330),
        collection=collection,
        material=mat_aluminum,
        vertices=128,
        bevel_width=0.0018,
        parent=platter_pivot,
    )
    create_cylinder(
        name="RecordWeightTopCap",
        radius=0.024,
        depth=0.002,
        location=(0.0, 0.0, 0.0418),
        collection=collection,
        material=mat_platter,
        vertices=96,
        bevel_width=0.0005,
        parent=platter_pivot,
    )
    create_cylinder(
        name="CenterSpindle",
        radius=0.0036,
        depth=0.009,
        location=(0.0, 0.0, 0.0455),
        collection=collection,
        material=mat_aluminum,
        vertices=48,
        bevel_width=0.0008,
        parent=platter_pivot,
    )

    # -----------------------------------------------------------------------
    # Machined Brushed-Aluminum Tonearm Assembly (Back-Right Deck)
    # -----------------------------------------------------------------------
    tonearm_base_pos = (0.196, 0.104, 0.043)

    # Anodized mounting flange & precision gimbal pillar
    create_cylinder(
        name="TonearmBaseFlange",
        radius=0.038,
        depth=0.007,
        location=(tonearm_base_pos[0], tonearm_base_pos[1], 0.0465),
        collection=collection,
        material=mat_gunmetal,
        vertices=96,
        bevel_width=0.0012,
    )
    create_cylinder(
        name="TonearmPillar",
        radius=0.021,
        depth=0.032,
        location=(tonearm_base_pos[0], tonearm_base_pos[1], 0.064),
        collection=collection,
        material=mat_aluminum,
        vertices=96,
        bevel_width=0.0014,
    )
    create_cylinder(
        name="TonearmGimbalCollar",
        radius=0.025,
        depth=0.012,
        location=(tonearm_base_pos[0], tonearm_base_pos[1], 0.080),
        collection=collection,
        material=mat_platter,
        vertices=72,
        bevel_width=0.0012,
    )

    # Tonearm pivot empty rotated gracefully over the vinyl grooves
    arm_pivot = bpy.data.objects.new("TonearmPivot", None)
    arm_pivot.location = (tonearm_base_pos[0], tonearm_base_pos[1], 0.081)
    arm_pivot.rotation_euler = Euler((0.0, 0.0, math.radians(-19.5)), "XYZ")
    link_to_collection(arm_pivot, collection)

    # Main brushed-aluminum tonearm tube (extends along -Y toward front-right vinyl grooves)
    bpy.ops.mesh.primitive_cylinder_add(
        vertices=64,
        radius=0.0044,
        depth=0.235,
        location=(0.0, -0.078, 0.0),
        rotation=(math.radians(90.0), 0.0, 0.0),
    )
    arm_tube = bpy.context.active_object
    arm_tube.name = "TonearmTube"
    arm_tube.data.materials.append(mat_aluminum)
    smooth_shade(arm_tube, 35.0)
    link_to_collection(arm_tube, collection)
    arm_tube.parent = arm_pivot

    # Rear machined counterweight + tracking-force dial ring
    bpy.ops.mesh.primitive_cylinder_add(
        vertices=72,
        radius=0.0145,
        depth=0.028,
        location=(0.0, 0.044, 0.0),
        rotation=(math.radians(90.0), 0.0, 0.0),
    )
    counterweight = bpy.context.active_object
    counterweight.name = "TonearmCounterweight"
    counterweight.data.materials.append(mat_aluminum)
    add_bevel(counterweight, width=0.0014, segments=3)
    smooth_shade(counterweight, 35.0)
    link_to_collection(counterweight, collection)
    counterweight.parent = arm_pivot

    bpy.ops.mesh.primitive_cylinder_add(
        vertices=72,
        radius=0.0152,
        depth=0.005,
        location=(0.0, 0.032, 0.0),
        rotation=(math.radians(90.0), 0.0, 0.0),
    )
    cw_ring = bpy.context.active_object
    cw_ring.name = "TonearmCounterweightRing"
    cw_ring.data.materials.append(mat_platter)
    add_bevel(cw_ring, width=0.0005, segments=2)
    smooth_shade(cw_ring, 35.0)
    link_to_collection(cw_ring, collection)
    cw_ring.parent = arm_pivot

    # Angled matte-obsidian headshell & audiophile cartridge over the record surface
    headshell_pivot = bpy.data.objects.new("HeadshellPivot", None)
    headshell_pivot.location = (0.0, -0.195, -0.001)
    headshell_pivot.rotation_euler = Euler((0.0, 0.0, math.radians(-22.0)), "XYZ")
    link_to_collection(headshell_pivot, collection)
    headshell_pivot.parent = arm_pivot

    create_box(
        name="TonearmHeadshell",
        size=(0.017, 0.042, 0.0055),
        location=(0.0, -0.018, 0.0),
        collection=collection,
        material=mat_platter,
        bevel_width=0.0012,
        parent=headshell_pivot,
    )
    create_box(
        name="PhonoCartridge",
        size=(0.013, 0.024, 0.0105),
        location=(0.0, -0.020, -0.0068),
        collection=collection,
        material=mat_gunmetal,
        bevel_width=0.0008,
        parent=headshell_pivot,
    )
    # Brushed-aluminum finger lift bar
    create_box(
        name="HeadshellFingerLift",
        size=(0.024, 0.0022, 0.0022),
        location=(0.014, -0.014, 0.0015),
        collection=collection,
        material=mat_aluminum,
        bevel_width=0.0004,
        parent=headshell_pivot,
    )

    return platter_pivot, Vector((0.02, 0.0, 0.055))


# ---------------------------------------------------------------------------
# 3-Point Studio Rim Lighting (Warm-White Key + Subtle Emerald Rim + Cool Fill)
# ---------------------------------------------------------------------------

def add_area_light(
    name: str,
    location: Tuple[float, float, float],
    target: Vector,
    color: Tuple[float, float, float],
    energy: float,
    size_x: float,
    size_y: float,
    collection: bpy.types.Collection,
    spread_deg: float = 95.0,
) -> bpy.types.Object:
    light_data = bpy.data.lights.new(name=name, type="AREA")
    light_data.shape = "RECTANGLE"
    light_data.size = size_x
    light_data.size_y = size_y
    light_data.color = color
    light_data.energy = energy
    if hasattr(light_data, "spread"):
        light_data.spread = math.radians(spread_deg)

    light_obj = bpy.data.objects.new(name=name, object_data=light_data)
    light_obj.location = location
    direction = target - Vector(location)
    light_obj.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()
    link_to_collection(light_obj, collection)
    return light_obj


def build_studio_lighting(collection: bpy.types.Collection, target: Vector) -> None:
    # 1. Warm-white overhead/front-left softbox key light (reveals concentric micro-grooves)
    add_area_light(
        name="KeyLight_WarmWhite",
        location=(-0.58, -0.52, 0.72),
        target=target,
        color=(1.0, 0.93, 0.84),
        energy=42.0,
        size_x=0.65,
        size_y=0.38,
        collection=collection,
        spread_deg=78.0,
    )

    # 2. Signature subtle emerald back-right rim strip light (skims platter chamfer & tonearm)
    add_area_light(
        name="RimLight_Emerald",
        location=(0.66, 0.56, 0.36),
        target=target,
        color=(0.12, 0.94, 0.62),
        energy=28.0,
        size_x=0.90,
        size_y=0.14,
        collection=collection,
        spread_deg=65.0,
    )

    # 3. Cool-neutral back-left rim/fill light (separates dark obsidian plinth from backdrop)
    add_area_light(
        name="FillRim_CoolWhite",
        location=(-0.62, 0.60, 0.44),
        target=target,
        color=(0.82, 0.89, 1.0),
        energy=18.0,
        size_x=0.80,
        size_y=0.24,
        collection=collection,
        spread_deg=90.0,
    )


# ---------------------------------------------------------------------------
# Camera Rig & Seamless 360-Degree 6-Second 60 FPS Looping Animation
# ---------------------------------------------------------------------------

def build_camera_and_animation(
    scene: bpy.types.Scene,
    collection: bpy.types.Collection,
    platter_pivot: bpy.types.Object,
    target_pos: Vector,
    total_frames: int,
    platter_turns: int,
) -> bpy.types.Object:
    # Target empty for clean Track-To camera aiming
    cam_target = bpy.data.objects.new("CameraTarget", None)
    cam_target.location = target_pos
    link_to_collection(cam_target, collection)

    # Orbit pivot centered on the turntable
    cam_orbit = bpy.data.objects.new("CameraOrbitPivot", None)
    cam_orbit.location = (target_pos.x, target_pos.y, 0.0)
    link_to_collection(cam_orbit, collection)

    cam_data = bpy.data.cameras.new("StudioCamera")
    cam_data.lens = 58.0
    cam_data.sensor_width = 36.0
    cam_data.clip_start = 0.05
    cam_data.clip_end = 50.0
    cam_data.dof.use_dof = True
    cam_data.dof.focus_object = cam_target
    cam_data.dof.aperture_fstop = 4.0

    cam_obj = bpy.data.objects.new("StudioCamera", cam_data)
    cam_obj.location = (-0.36, -0.50, 0.34)
    cam_obj.parent = cam_orbit
    link_to_collection(cam_obj, collection)

    track = cam_obj.constraints.new(type="TRACK_TO")
    track.target = cam_target
    track.track_axis = "TRACK_NEGATIVE_Z"
    track.up_axis = "UP_Y"

    scene.camera = cam_obj

    # Seamless loop keyframes: frame 1 -> 0 rad, frame (total_frames + 1) -> full integer turns.
    # Because frame_end == total_frames, frame N wraps into frame 1 with zero duplicate frame!
    loop_end_frame = total_frames + 1

    # 1. Turntable platter clockwise rotation (negative Z in Blender right-handed coords)
    platter_pivot.rotation_mode = "XYZ"
    platter_pivot.rotation_euler = (0.0, 0.0, 0.0)
    platter_pivot.keyframe_insert(data_path="rotation_euler", index=2, frame=1)
    platter_pivot.rotation_euler = (0.0, 0.0, -2.0 * math.pi * platter_turns)
    platter_pivot.keyframe_insert(data_path="rotation_euler", index=2, frame=loop_end_frame)
    set_linear_fcurves(platter_pivot)

    # 2. Smooth 360-degree studio camera orbit around the turntable
    cam_orbit.rotation_mode = "XYZ"
    cam_orbit.rotation_euler = (0.0, 0.0, 0.0)
    cam_orbit.keyframe_insert(data_path="rotation_euler", index=2, frame=1)
    cam_orbit.rotation_euler = (0.0, 0.0, 2.0 * math.pi)
    cam_orbit.keyframe_insert(data_path="rotation_euler", index=2, frame=loop_end_frame)
    set_linear_fcurves(cam_orbit)

    return cam_obj


# ---------------------------------------------------------------------------
# Rendering Outputs (Poster PNG, PNG Sequence, WebM VP9 Loop)
# ---------------------------------------------------------------------------

def render_poster(scene: bpy.types.Scene, output_dir: Path) -> Path:
    poster_path = output_dir / "studio-platter-poster.png"
    scene.frame_set(1)
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGB"
    scene.render.image_settings.color_depth = "8"
    scene.render.image_settings.compression = 15
    scene.render.filepath = str(poster_path)
    bpy.ops.render.render(write_still=True)
    return poster_path


def render_png_sequence(scene: bpy.types.Scene, output_dir: Path) -> Path:
    frames_dir = output_dir / "frames"
    frames_dir.mkdir(parents=True, exist_ok=True)
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGB"
    scene.render.image_settings.color_depth = "8"
    scene.render.image_settings.compression = 15
    scene.render.filepath = str(frames_dir / "studio-platter-")
    bpy.ops.render.render(animation=True)
    return frames_dir


def render_webm_loop(scene: bpy.types.Scene, output_dir: Path) -> Path:
    webm_path = output_dir / "studio-platter-loop.webm"
    render = scene.render
    render.image_settings.file_format = "FFMPEG"
    render.ffmpeg.format = "WEBM"
    render.ffmpeg.codec = "WEBM"  # VP9 in Blender 4.x FFmpeg encoder
    render.ffmpeg.constant_rate_factor = "MEDIUM"
    render.ffmpeg.ffmpeg_preset = "GOOD"
    render.ffmpeg.gopsize = scene.render.fps
    render.ffmpeg.audio_codec = "NONE"
    render.filepath = str(webm_path)
    bpy.ops.render.render(animation=True)
    return webm_path


def main() -> None:
    args = parse_args()
    width, height = parse_resolution(args.resolution)
    total_frames = max(2, int(round(args.fps * args.duration)))
    output_dir: Path = args.output_dir.resolve()
    output_dir.mkdir(parents=True, exist_ok=True)

    scene, studio_col = reset_scene()
    configure_world(scene)
    configure_render_engine(
        scene=scene,
        engine_choice=args.engine,
        samples=args.samples,
        width=width,
        height=height,
        fps=args.fps,
        total_frames=total_frames,
    )

    platter_pivot, target_pos = build_turntable_scene(studio_col)
    build_studio_lighting(studio_col, target_pos)
    build_camera_and_animation(
        scene=scene,
        collection=studio_col,
        platter_pivot=platter_pivot,
        target_pos=target_pos,
        total_frames=total_frames,
        platter_turns=args.platter_turns,
    )

    if args.save_blend is not None:
        blend_path = args.save_blend.resolve()
        blend_path.parent.mkdir(parents=True, exist_ok=True)
        bpy.ops.wm.save_as_mainfile(filepath=str(blend_path))
        print(f"[blender] saved scene file: {blend_path}")

    poster = render_poster(scene, output_dir)
    print(f"[blender] rendered poster frame: {poster}")

    if args.poster_only:
        return

    if args.format in ("PNG_SEQUENCE", "BOTH"):
        frames_dir = render_png_sequence(scene, output_dir)
        print(f"[blender] rendered {total_frames} PNG frames to: {frames_dir}")

    if args.format in ("WEBM", "BOTH"):
        webm = render_webm_loop(scene, output_dir)
        print(f"[blender] rendered WebM VP9 loop: {webm}")


if __name__ == "__main__":
    main()
