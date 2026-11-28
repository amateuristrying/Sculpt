"""Official Microsoft TRELLIS.2 Linux/NVIDIA inference adapter (Experimental).

Requires Linux x86_64, NVIDIA CUDA GPU with >= 24 GB VRAM, pinned local weights under
`models/trellis-2/`, and compiled CUDA extensions (flash-attn, nvdiffrast, CuMesh,
FlexGEMM, o-voxel). Never silently falls back to CPU or non-CUDA backends.
"""
from __future__ import annotations

import importlib
import json
import os
from pathlib import Path
import platform
import struct
import sys
import time
from typing import Any, Callable

from .config import read_elf_machine
from .memory import peak_process_memory_mb

TRELLIS2_SPEC = json.loads(
    (Path(__file__).resolve().parents[1] / "trellis2-runtime-spec.json").read_text(encoding="utf-8")
)

REQUIRED_OPERATORS = tuple(TRELLIS2_SPEC["requiredOperators"])
MINIMUM_VRAM_GB = float(TRELLIS2_SPEC.get("minimumVramGb", 24.0))


def _image_dimensions(blob: bytes, mime_type: str) -> tuple[int | None, int | None]:
    """Read pixel dimensions from embedded PNG/JPEG/WEBP image bytes without Pillow."""
    if mime_type == "image/png" and len(blob) >= 24 and blob[:8] == b"\x89PNG\r\n\x1a\n":
        w, h = struct.unpack(">II", blob[16:24])
        return w, h
    if mime_type == "image/webp" and len(blob) >= 30 and blob[:4] == b"RIFF" and blob[8:12] == b"WEBP":
        chunk = blob[12:16]
        if chunk == b"VP8X" and len(blob) >= 30:
            w = 1 + int.from_bytes(blob[24:27], "little")
            h = 1 + int.from_bytes(blob[27:30], "little")
            return w, h
        if chunk == b"VP8 " and len(blob) >= 30:
            w = int.from_bytes(blob[26:28], "little") & 0x3FFF
            h = int.from_bytes(blob[28:30], "little") & 0x3FFF
            return w, h
        if chunk == b"VP8L" and len(blob) >= 25:
            bits = int.from_bytes(blob[21:25], "little")
            return (bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1
    return None, None


def inspect_exported_glb(glb_path: Path) -> dict[str, Any]:
    """Inspect a binary GLB (glTF 2.0) to report geometry counts and truthful material/texture channels."""
    raw = Path(glb_path).read_bytes()
    if len(raw) < 28 or raw[:4] != b"glTF":
        raise ValueError("Generated file is not a valid binary GLB.")
    version, total_len = struct.unpack_from("<II", raw, 4)
    if version != 2 or total_len != len(raw):
        raise ValueError("Generated GLB header length or glTF version is invalid.")

    offset = 12
    gltf: dict[str, Any] | None = None
    bin_chunk = b""
    while offset + 8 <= len(raw):
        chunk_len, chunk_type = struct.unpack_from("<II", raw, offset)
        offset += 8
        chunk_data = raw[offset : offset + chunk_len]
        if len(chunk_data) != chunk_len:
            raise ValueError("Truncated GLB chunk.")
        offset += chunk_len
        if chunk_type == 0x4E4F534A:  # JSON
            gltf = json.loads(chunk_data.decode("utf-8"))
        elif chunk_type == 0x004E4942:  # BIN
            bin_chunk = chunk_data

    if not isinstance(gltf, dict):
        raise ValueError("GLB is missing a glTF JSON chunk.")

    accessors = gltf.get("accessors", [])
    vertex_count = 0
    face_count = 0
    for mesh in gltf.get("meshes", []):
        for prim in mesh.get("primitives", []):
            attrs = prim.get("attributes", {})
            pos_idx = attrs.get("POSITION")
            if isinstance(pos_idx, int) and 0 <= pos_idx < len(accessors):
                vertex_count += int(accessors[pos_idx].get("count", 0))
            idx_idx = prim.get("indices")
            if isinstance(idx_idx, int) and 0 <= idx_idx < len(accessors):
                face_count += int(accessors[idx_idx].get("count", 0)) // 3
            elif isinstance(pos_idx, int) and 0 <= pos_idx < len(accessors):
                face_count += int(accessors[pos_idx].get("count", 0)) // 3

    channels: list[str] = []
    has_base_color = False
    has_metallic_roughness = False
    has_normal_map = False
    has_occlusion = False
    has_emissive = False

    for mat in gltf.get("materials", []):
        pbr = mat.get("pbrMetallicRoughness") or {}
        if "baseColorTexture" in pbr or "baseColorFactor" in pbr:
            has_base_color = True
        if "metallicRoughnessTexture" in pbr:
            has_metallic_roughness = True
        if "normalTexture" in mat:
            has_normal_map = True
        if "occlusionTexture" in mat:
            has_occlusion = True
        if "emissiveTexture" in mat:
            has_emissive = True

    if has_base_color:
        channels.append("diffuse_color")
    if has_normal_map:
        channels.append("normal")
    if has_metallic_roughness:
        channels.extend(["roughness", "metallic"])
    if has_occlusion:
        channels.append("ambient_occlusion")
    if has_emissive:
        channels.append("emissive")
    if not channels:
        channels.append("vertex_color")

    images_meta: list[dict[str, Any]] = []
    buffer_views = gltf.get("bufferViews", [])
    for idx, img in enumerate(gltf.get("images", [])):
        mime = img.get("mimeType", "application/octet-stream")
        bv_idx = img.get("bufferView")
        w, h = None, None
        byte_len = None
        if isinstance(bv_idx, int) and 0 <= bv_idx < len(buffer_views) and bin_chunk:
            bv = buffer_views[bv_idx]
            start = int(bv.get("byteOffset", 0))
            length = int(bv.get("byteLength", 0))
            blob = bin_chunk[start : start + length]
            byte_len = len(blob)
            w, h = _image_dimensions(blob, mime)
        images_meta.append(
            {
                "index": idx,
                "mimeType": mime,
                "width": w,
                "height": h,
                "byteLength": byte_len,
            }
        )

    # Full PBR requires colour + normal + roughness + metallic.
    full_pbr = has_base_color and has_normal_map and has_metallic_roughness
    return {
        "vertices": vertex_count,
        "faces": face_count,
        "materialChannels": channels,
        "hasNormalMap": has_normal_map,
        "pbr": full_pbr,
        "textures": images_meta,
    }


def check_trellis2_environment(root: Path, *, require_cuda: bool = True) -> dict[str, Any]:
    """Verify Linux x86_64 host ABI, pinned weights, CUDA >= 24 GB VRAM, and required CUDA operators."""
    if not sys.platform.startswith("linux"):
        raise RuntimeError(
            f"Official TRELLIS.2 adapter only targets Linux x86_64 + NVIDIA CUDA (detected {sys.platform})."
        )
    elf_arch = read_elf_machine(Path(sys.executable))
    mach = (elf_arch or platform.machine()).lower()
    if mach not in {"x86_64", "amd64"}:
        raise RuntimeError(
            f"Official TRELLIS.2 requires x86_64 Python (detected {mach}); ARM64 is unsupported."
        )

    model_dir = root / "models" / "trellis-2"
    missing_artifacts = [
        rel for rel in TRELLIS2_SPEC["artifacts"] if not (root / rel).is_file()
    ]
    if not (model_dir / "pipeline.json").is_file():
        missing_artifacts.append("models/trellis-2/pipeline.json")

    operator_status: dict[str, bool] = {}
    missing_operators: list[str] = []
    for mod_name in REQUIRED_OPERATORS:
        try:
            importlib.import_module(mod_name)
            operator_status[mod_name] = True
        except Exception:
            operator_status[mod_name] = False
            missing_operators.append(mod_name)

    if missing_operators:
        raise RuntimeError(
            "Missing required TRELLIS.2 Python/CUDA operator packages: "
            + ", ".join(missing_operators)
            + ". Install pinned dependencies from backend/requirements.trellis2-linux-cuda.txt on Linux x86_64 + CUDA."
        )

    import torch

    cuda_available = bool(hasattr(torch, "cuda") and torch.cuda.is_available())
    if require_cuda and not cuda_available:
        raise RuntimeError(
            "TRELLIS.2 requires an active NVIDIA CUDA GPU; Sculpt never silently falls back to CPU."
        )

    vram_gb: float | None = None
    device_name: str | None = None
    if cuda_available:
        props = torch.cuda.get_device_properties(0)
        device_name = props.name
        vram_gb = round(props.total_memory / (1024**3), 2)
        if vram_gb < MINIMUM_VRAM_GB:
            raise RuntimeError(
                f"Detected NVIDIA GPU '{device_name}' has {vram_gb:.1f} GB VRAM, below the {MINIMUM_VRAM_GB:.0f} GB TRELLIS.2 minimum."
            )

    if missing_artifacts:
        raise RuntimeError(
            f"Missing {len(missing_artifacts)} pinned TRELLIS.2 weight artifact(s) (first: {missing_artifacts[0]}). Install optional model weights first."
        )

    return {
        "installed": True,
        "cudaAvailable": cuda_available,
        "cudaVersion": getattr(torch.version, "cuda", None),
        "cudaDeviceName": device_name,
        "vramTotalGb": vram_gb,
        "torchVersion": torch.__version__,
        "operators": operator_status,
    }


def _load_masked_image(source_path: Path, mask_path: Path | None, background_mode: str):
    from PIL import Image

    image = Image.open(source_path)
    if mask_path is not None and mask_path.is_file():
        rgb = image.convert("RGB")
        alpha = Image.open(mask_path).convert("L")
        if alpha.size != rgb.size:
            alpha = alpha.resize(rgb.size, Image.Resampling.BILINEAR)
        rgb.putalpha(alpha)
        return rgb
    if background_mode == "keep" and image.mode == "RGBA":
        return image
    return image.convert("RGBA") if image.mode == "RGBA" else image.convert("RGB")


def generate(
    request: dict[str, Any],
    root: Path,
    emit: Callable[[str, float, str], None],
) -> dict[str, Any]:
    """Run offline TRELLIS.2 image-to-3D reconstruction on Linux x64 + CUDA >= 24 GB VRAM."""
    start_time = time.monotonic()
    device = str(request.get("device") or "").lower()
    if device != "cuda":
        raise ValueError(
            f"TRELLIS.2 requires CUDA execution (got device='{device or 'unspecified'}'); CPU and non-CUDA devices are unsupported."
        )

    emit("analyzing", 5.0, "Checking Linux x64 CUDA environment and 24 GB+ VRAM floor")
    env_info = check_trellis2_environment(root, require_cuda=True)

    quality_id = str(request.get("quality") or "balanced").lower()
    quality_cfg = next(
        (q for q in TRELLIS2_SPEC["qualities"] if q["id"] == quality_id),
        None,
    )
    if quality_cfg is None:
        raise ValueError(f"Unsupported quality preset '{quality_id}' for TRELLIS.2.")

    os.environ.setdefault("PYTORCH_CUDA_ALLOC_CONF", "expandable_segments:True")

    import torch
    from trellis2.pipelines import Trellis2ImageTo3DPipeline
    import o_voxel

    source_path = Path(request["sourcePath"])
    output_path = Path(request["outputPath"])
    mask_raw = request.get("maskPath")
    mask_path = Path(mask_raw) if mask_raw else None
    background_mode = str(request.get("background") or "auto")

    emit("loading", 15.0, "Loading pinned TRELLIS.2-4B checkpoints from local storage")
    model_dir = root / "models" / "trellis-2"
    torch.cuda.reset_peak_memory_stats()
    pipeline = Trellis2ImageTo3DPipeline.from_pretrained(str(model_dir), local_files_only=True)
    pipeline.cuda()

    image = _load_masked_image(source_path, mask_path, background_mode)
    pipeline_type = str(quality_cfg["pipelineType"])

    emit("geometry", 35.0, f"Generating O-Voxel shape and material latents ({pipeline_type}^3)")
    outputs = pipeline.run(image, pipeline_type=pipeline_type)
    mesh = outputs[0]
    mesh.simplify(16777216)

    emit("surface", 75.0, "Extracting textured GLB via o-voxel postprocess")
    glb = o_voxel.postprocess.to_glb(
        vertices=mesh.vertices,
        faces=mesh.faces,
        attr_volume=mesh.attrs,
        coords=mesh.coords,
        attr_layout=mesh.layout,
        voxel_size=mesh.voxel_size,
        aabb=[[-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]],
        decimation_target=int(quality_cfg["decimationTarget"]),
        texture_size=int(quality_cfg["textureSize"]),
        remesh=True,
        remesh_band=1,
        remesh_project=0,
        verbose=False,
    )

    emit("preparing", 92.0, "Writing and inspecting GLB material channels")
    output_path.parent.mkdir(parents=True, exist_ok=True)
    tmp_glb = output_path.with_suffix(".glb.tmp")
    glb.export(str(tmp_glb), extension_webp=False)
    tmp_glb.replace(output_path)

    glb_info = inspect_exported_glb(output_path)
    peak_vram_mb = round(torch.cuda.max_memory_allocated() / (1024 * 1024), 1)
    peak_ram_mb = peak_process_memory_mb()
    elapsed = round(time.monotonic() - start_time, 2)

    return {
        "engine": "trellis-2",
        "engineRevision": TRELLIS2_SPEC["sourceRevision"],
        "modelRevision": TRELLIS2_SPEC["modelRevision"],
        "device": "cuda",
        "cudaVersion": env_info["cudaVersion"],
        "cudaDeviceName": env_info["cudaDeviceName"],
        "torchVersion": env_info["torchVersion"],
        "vramTotalGb": env_info["vramTotalGb"],
        "peakVramMb": peak_vram_mb,
        "peakMemoryMb": peak_ram_mb,
        "pipelineType": pipeline_type,
        "textureSize": int(quality_cfg["textureSize"]),
        "faces": glb_info["faces"],
        "vertices": glb_info["vertices"],
        "materialChannels": glb_info["materialChannels"],
        "pbr": glb_info["pbr"],
        "hasNormalMap": glb_info["hasNormalMap"],
        "textures": glb_info["textures"],
        "canRefine": False,
        "operation": "generate",
        "totalSeconds": elapsed,
    }
