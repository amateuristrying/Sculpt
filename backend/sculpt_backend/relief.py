"""Apache-2.0-only Depth Anything V2 Small adapter helper for Sculpt Relief Mode.

HARD LICENCE GATE: Only `depth-anything/Depth-Anything-V2-Small-hf` (Apache-2.0)
is allowed. Base and Large checkpoints carry CC-BY-NC-4.0 restrictions and are
unconditionally refused. Never makes network calls at inference time.
"""
from __future__ import annotations

from dataclasses import dataclass

ALLOWED_DEPTH_MODEL_ID = "depth-anything/Depth-Anything-V2-Small-hf"
ALLOWED_DEPTH_MODEL_LICENSE = "Apache-2.0"

FORBIDDEN_NON_COMMERCIAL_TOKENS = (
    "base",
    "large",
    "giant",
    "depth-anything-v2-base",
    "depth-anything-v2-large",
)


@dataclass(frozen=True)
class ReliefModelPolicy:
    model_id: str
    license_id: str
    commercial_allowed: bool
    offline_only: bool


def validate_relief_model_id(model_id: str) -> ReliefModelPolicy:
    """Enforce strict Apache-2.0 Small-only allowlist for relief depth estimation."""
    normalized = model_id.strip()
    lower = normalized.lower()
    if any(token in lower for token in FORBIDDEN_NON_COMMERCIAL_TOKENS):
        raise ValueError(
            f"Refused non-commercial or disallowed depth model '{model_id}'. "
            "Only Depth Anything V2 Small (Apache-2.0) is permitted in Sculpt."
        )
    if normalized != ALLOWED_DEPTH_MODEL_ID:
        raise ValueError(
            f"Unapproved depth model '{model_id}'. "
            f"Allowed model: {ALLOWED_DEPTH_MODEL_ID} ({ALLOWED_DEPTH_MODEL_LICENSE})."
        )
    return ReliefModelPolicy(
        model_id=ALLOWED_DEPTH_MODEL_ID,
        license_id=ALLOWED_DEPTH_MODEL_LICENSE,
        commercial_allowed=True,
        offline_only=True,
    )


def estimate_depth_preflight(width: int, height: int, resolution: int) -> dict[str, object]:
    """Return conservative CPU/RAM/disk estimates before running relief generation."""
    if width <= 0 or height <= 0 or resolution < 16 or resolution > 256:
        raise ValueError("Invalid relief dimensions or grid resolution (expected 16..=256)")
    triangles = (resolution - 1) * (resolution - 1) * 4 + (resolution - 1) * 8
    est_ram_mb = round(180 + (resolution * resolution) * 0.012, 1)
    return {
        "modelId": ALLOWED_DEPTH_MODEL_ID,
        "license": ALLOWED_DEPTH_MODEL_LICENSE,
        "gridResolution": resolution,
        "estimatedTriangles": triangles,
        "estimatedWorkingRamMb": est_ram_mb,
        "offlineOnly": True,
    }
