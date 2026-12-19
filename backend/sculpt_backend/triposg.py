"""Experimental TripoSG consumer-CUDA spike adapter (`v1.3.1`).

Targets NVIDIA CUDA GPUs with >= 8 GB VRAM in a dedicated per-engine Python
environment (`<runtime>/engines/triposg/venv`). Enforces two strict guardrails:

1. **RMBG-1.4 commercial-licence bypass:** hard-refuses any request attempting
   to load ``briaai/RMBG-1.4`` or ``briaai/RMBG-2.0`` and requires pre-masked
   RGBA inputs (or explicit ``background="keep"``) supplied by Sculpt.
2. **Truthful backend & material reporting:** CUDA-only with zero silent CPU
   or MPS downgrade; inspects exported GLBs directly and keeps ``claimsPbr``
   strictly ``false`` for shape-only outputs.
"""
from __future__ import annotations

import importlib
import json
from pathlib import Path
import time
from typing import Any, Callable

from .memory import peak_process_memory_mb
from .trellis2 import inspect_exported_glb

TRIPOSG_SPEC = json.loads(
    (Path(__file__).resolve().parents[1] / "triposg-runtime-spec.json").read_text(encoding="utf-8")
)

MINIMUM_VRAM_GB = float(TRIPOSG_SPEC.get("minimumVramGb", 8.0))
FORBIDDEN_AUX_MODELS = tuple(TRIPOSG_SPEC.get("forbiddenAuxiliaryModels", ("briaai/RMBG-1.4", "briaai/RMBG-2.0")))
REQUIRED_OPERATORS = tuple(TRIPOSG_SPEC.get("requiredOperators", ("torch", "diffusers", "transformers", "trimesh", "triposg")))


def validate_rmbg_bypass(request: dict[str, Any]) -> None:
    """Reject requests that try to invoke BRIA RMBG models or lack Sculpt preprocessing."""
    bg_model = str(request.get("backgroundRemovalModel") or request.get("mattingModel") or "").strip()
    if bg_model:
        lower = bg_model.lower()
        for forbidden in FORBIDDEN_AUX_MODELS:
            if forbidden.lower() in lower or "rmbg" in lower:
                raise ValueError(
                    f"Refused auxiliary matting model '{bg_model}': BRIA RMBG models carry "
                    "non-commercial licence restrictions. Supply a Sculpt pre-masked RGBA PNG instead."
                )
    if request.get("enableAutoMatting") is True:
        raise ValueError(
            "TripoSG upstream auto-matting (briaai/RMBG-1.4) is disabled in Sculpt. "
            "Supply maskPath or background='keep'."
        )
    background_mode = str(request.get("background") or "auto").lower()
    mask_path = request.get("maskPath")
    if background_mode != "keep" and not mask_path:
        raise ValueError(
            "TripoSG requires a Sculpt-supplied maskPath (or background='keep') to bypass briaai/RMBG-1.4."
        )


def per_engine_venv_dir(runtime_root: Path) -> Path:
    """Return the isolated per-engine environment directory for TripoSG."""
    return Path(runtime_root) / TRIPOSG_SPEC["perEngineVenv"]


def check_triposg_environment(root: Path, *, require_cuda: bool = True) -> dict[str, Any]:
    """Check TripoSG per-engine dependencies and CUDA >= 8 GB VRAM without silent CPU fallback."""
    venv_dir = per_engine_venv_dir(root)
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
            "Missing required TripoSG environment packages: "
            + ", ".join(missing_operators)
            + f". Install in isolated venv '{venv_dir}' on an 8-12 GB+ NVIDIA CUDA host."
        )

    import torch

    cuda_available = bool(hasattr(torch, "cuda") and torch.cuda.is_available())
    if require_cuda and not cuda_available:
        raise RuntimeError(
            "TripoSG spike requires an active NVIDIA CUDA GPU; Sculpt never silently falls back to CPU or MPS."
        )

    vram_gb: float | None = None
    device_name: str | None = None
    if cuda_available:
        props = torch.cuda.get_device_properties(0)
        device_name = props.name
        vram_gb = round(props.total_memory / (1024**3), 2)
        if vram_gb < MINIMUM_VRAM_GB:
            raise RuntimeError(
                f"Detected NVIDIA GPU '{device_name}' has {vram_gb:.1f} GB VRAM, below the {MINIMUM_VRAM_GB:.0f} GB TripoSG minimum."
            )

    return {
        "installed": True,
        "venvPath": str(venv_dir),
        "cudaAvailable": cuda_available,
        "cudaVersion": getattr(torch.version, "cuda", None),
        "cudaDeviceName": device_name,
        "vramTotalGb": vram_gb,
        "torchVersion": torch.__version__,
        "operators": operator_status,
        "rmbgBypassed": True,
    }


def _load_masked_rgba(source_path: Path, mask_path: Path | None, background_mode: str):
    from PIL import Image

    image = Image.open(source_path)
    if mask_path is not None and mask_path.is_file():
        rgb = image.convert("RGB")
        alpha = Image.open(mask_path).convert("L")
        if alpha.size != rgb.size:
            alpha = alpha.resize(rgb.size, Image.Resampling.BILINEAR)
        rgb.putalpha(alpha)
        return rgb
    if background_mode == "keep":
        return image.convert("RGBA") if image.mode == "RGBA" else image.convert("RGB")
    raise ValueError("Missing valid maskPath for TripoSG RMBG-1.4 bypass.")


def generate(
    request: dict[str, Any],
    root: Path,
    emit: Callable[[str, float, str], None],
) -> dict[str, Any]:
    """Run offline TripoSG shape-only image-to-3D reconstruction on CUDA >= 8 GB VRAM."""
    start_time = time.monotonic()
    device = str(request.get("device") or "").lower()
    if device != "cuda":
        raise ValueError(
            f"TripoSG spike only permits device='cuda' (got '{device or 'unspecified'}'); "
            "CPU and MPS are unproven and never silently substituted."
        )

    validate_rmbg_bypass(request)

    emit("analyzing", 5.0, "Checking isolated TripoSG CUDA environment (>= 8 GB VRAM)")
    env_info = check_triposg_environment(root, require_cuda=True)

    quality_id = str(request.get("quality") or "balanced").lower()
    quality_cfg = next((q for q in TRIPOSG_SPEC["qualities"] if q["id"] == quality_id), None)
    if quality_cfg is None:
        raise ValueError(f"Unsupported quality preset '{quality_id}' for TripoSG.")

    import torch
    from triposg.pipelines.pipeline_triposg import TripoSGPipeline

    source_path = Path(request["sourcePath"])
    output_path = Path(request["outputPath"])
    mask_raw = request.get("maskPath")
    mask_path = Path(mask_raw) if mask_raw else None
    background_mode = str(request.get("background") or "auto").lower()

    model_dir = root / "models" / "triposg"
    if not model_dir.is_dir():
        raise RuntimeError(f"TripoSG local weights directory missing: {model_dir}")

    emit("loading", 20.0, "Loading pinned TripoSG weights offline (RMBG-1.4 bypassed)")
    torch.cuda.reset_peak_memory_stats()
    pipe = TripoSGPipeline.from_pretrained(str(model_dir), local_files_only=True).to("cuda")
    image = _load_masked_rgba(source_path, mask_path, background_mode)

    emit("geometry", 45.0, f"Generating SDF shape mesh ({quality_cfg['numInferenceSteps']} steps)")
    result = pipe(
        image,
        num_inference_steps=int(quality_cfg["numInferenceSteps"]),
        guidance_scale=7.0,
    )
    mesh = result.samples[0]

    emit("preparing", 90.0, "Writing shape-only GLB and inspecting channels")
    output_path.parent.mkdir(parents=True, exist_ok=True)
    tmp_glb = output_path.with_suffix(".glb.tmp")
    mesh.export(str(tmp_glb))
    tmp_glb.replace(output_path)

    glb_info = inspect_exported_glb(output_path)
    # TripoSG produces geometry only — never advertise full PBR.
    return {
        "engine": "triposg",
        "status": "experimental_spike",
        "device": "cuda",
        "cudaVersion": env_info["cudaVersion"],
        "cudaDeviceName": env_info["cudaDeviceName"],
        "torchVersion": env_info["torchVersion"],
        "vramTotalGb": env_info["vramTotalGb"],
        "peakVramMb": round(torch.cuda.max_memory_allocated() / (1024 * 1024), 1),
        "peakMemoryMb": peak_process_memory_mb(),
        "faces": glb_info["faces"],
        "vertices": glb_info["vertices"],
        "materialChannels": glb_info["materialChannels"],
        "outputKind": "shape_only",
        "claimsPbr": False,
        "pbr": False,
        "hasNormalMap": glb_info["hasNormalMap"],
        "rmbgBypassed": True,
        "canRefine": False,
        "operation": "generate",
        "totalSeconds": round(time.monotonic() - start_time, 2),
    }
