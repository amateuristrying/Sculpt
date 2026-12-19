"""Per-component auxiliary-licence audit and subset pin validator for Pixal3D (`v1.3.2`).

Resolves Pixal3D's NOTICE-versus-code discrepancy:
- Upstream repo cards claim MIT, but ``inference.py`` loads a Meta DINOv3 mirror,
  MoGe-2 weights, an unspecified ``rembg`` model, and relies on the TRELLIS.2
  compiled environment (including ``nvdiffrast`` NC and an unpinned GitHub
  ``utils3d`` wheel URL).
- Whole-repo mirroring (46 GB including multi-view cascades) is hard-refused.
"""
from __future__ import annotations

from typing import Any

FULL_REPO_SIZE_BYTES = 46_000_000_000
MAX_SINGLE_IMAGE_SUBSET_BYTES = 20_000_000_000

PIXAL3D_COMPONENT_AUDIT: tuple[dict[str, Any], ...] = (
    {
        "component": "Pixal3D code & single-image weights",
        "source": "TencentARC/Pixal3D",
        "listedInNotice": True,
        "license": "MIT",
        "status": "cleared",
        "requiredAtInference": True,
        "note": "Repo LICENSE and HF card declare MIT; pin exact revision and subset hashes before download.",
    },
    {
        "component": "DINOv2",
        "source": "facebookresearch/dinov2",
        "listedInNotice": True,
        "license": "Apache-2.0",
        "status": "cleared",
        "requiredAtInference": False,
        "note": "Listed in NOTICE; inference.py actually loads a DINOv3 mirror.",
    },
    {
        "component": "DINOv3 mirror",
        "source": "camenduru/dinov3-vitl16-pretrain-lvd1689m",
        "listedInNotice": False,
        "license": "Meta DINOv3 License (omitted from NOTICE)",
        "status": "blocked_unresolved",
        "requiredAtInference": True,
        "note": "Hard gate: verify redistribution/commercial terms against the official Meta DINOv3 license before adoption.",
    },
    {
        "component": "MoGe-2",
        "source": "Ruicheng/moge-2-vitl",
        "listedInNotice": False,
        "license": "Unknown (NOTICE lists MoGe v1 MIT, not moge-2-vitl weights)",
        "status": "blocked_unresolved",
        "requiredAtInference": False,
        "note": "Bypassable via explicit --fov parameter; weights still require verification if enabled.",
    },
    {
        "component": "rembg automatic matting",
        "source": "rembg default model inside preprocess_image",
        "listedInNotice": False,
        "license": "Unknown (model variant unpinned in upstream docs)",
        "status": "blocked_bypassable",
        "requiredAtInference": False,
        "note": "Must be bypassed by supplying Sculpt pre-masked RGBA images.",
    },
    {
        "component": "nvdiffrast (via TRELLIS.2 env)",
        "source": "NVlabs/nvdiffrast@v0.4.0",
        "listedInNotice": False,
        "license": "NVIDIA Source Code License (Non-Commercial)",
        "status": "blocked_non_commercial",
        "requiredAtInference": True,
        "note": "Required by the o-voxel/TRELLIS.2 texturing environment unless replaced with a permissive rasterizer.",
    },
    {
        "component": "utils3d GitHub release wheel",
        "source": "unpinned GitHub release URL in upstream install instructions",
        "listedInNotice": False,
        "license": "MIT (supply-chain hash pin missing)",
        "status": "blocked_supply_chain",
        "requiredAtInference": True,
        "note": "Must be SHA-256 pinned in a lockfile before unattended installation.",
    },
    {
        "component": "natten==0.21.0",
        "source": "SHI-Labs/NATTEN",
        "listedInNotice": False,
        "license": "MIT (per-arch CUDA build required)",
        "status": "needs_pin_and_build_check",
        "requiredAtInference": True,
        "note": "Pin wheel/digest per CUDA architecture during Linux x64 spike.",
    },
)


def evaluate_pixal3d_audit(
    components: tuple[dict[str, Any], ...] | list[dict[str, Any]] = PIXAL3D_COMPONENT_AUDIT,
    *,
    subset_download_bytes: int | None = None,
    includes_multiview_weights: bool = False,
) -> dict[str, Any]:
    """Return a fail-closed adoption verdict for Pixal3D based on aux deps and subset size."""
    blockers: list[str] = []
    required_unresolved: list[str] = []
    for comp in components:
        status = str(comp.get("status", "unknown"))
        if comp.get("requiredAtInference") and status != "cleared":
            required_unresolved.append(f"{comp['component']} ({status}: {comp['license']})")
        elif status == "blocked_non_commercial" and comp.get("requiredAtInference"):
            blockers.append(f"Non-commercial dependency required: {comp['component']}")

    blockers.extend(required_unresolved)
    if includes_multiview_weights:
        blockers.append("Whole-repo or multi-view cascade mirroring is prohibited; pin single-image subset only.")
    if subset_download_bytes is not None and subset_download_bytes > MAX_SINGLE_IMAGE_SUBSET_BYTES:
        blockers.append(
            f"Requested subset ({subset_download_bytes} bytes) exceeds the single-image budget "
            f"({MAX_SINGLE_IMAGE_SUBSET_BYTES} bytes); refusing whole-repo mirror."
        )

    adoption_blocked = bool(blockers)
    return {
        "engineId": "pixal3d",
        "decision": "hold_blocked" if adoption_blocked else "eligible_for_benchmark",
        "adoptionBlocked": adoption_blocked,
        "claimsPbr": False,
        "noticeDiscrepancies": [c["component"] for c in components if not c.get("listedInNotice")],
        "blockers": blockers,
        "components": list(components),
    }
