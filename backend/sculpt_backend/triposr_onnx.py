"""Sculpt-owned TripoSR ONNX export contract & DirectML preflight (`v1.3.5`).

Defines a clean, pinned export contract from MIT ``stabilityai/TripoSR``
(revision ``5b521936``) with host-side marching cubes — explicitly rejecting
third-party community re-exports that carry conflicting licence metadata.
Never silently downgrades DirectML/GPU requests to CPU execution.
"""
from __future__ import annotations

import platform
import sys
from typing import Any

UPSTREAM_MODEL_REPO = "stabilityai/TripoSR"
UPSTREAM_MODEL_REVISION = "5b521936"
UPSTREAM_MODEL_LICENSE = "MIT"

REJECTED_COMMUNITY_REEXPORTS = (
    "brodatech/triposr-onnx",
    "heliosoph/triposr-onnx",
)

EXPORT_CONTRACT: dict[str, Any] = {
    "sourceRepository": UPSTREAM_MODEL_REPO,
    "sourceRevision": UPSTREAM_MODEL_REVISION,
    "sourceLicense": UPSTREAM_MODEL_LICENSE,
    "owner": "sculpt_owned_export_only",
    "opset": 17,
    "graphs": [
        {
            "name": "image_to_triplane",
            "inputs": ["image_rgb_512"],
            "outputs": ["triplane_features"],
        },
        {
            "name": "nerf_mlp_sampler",
            "inputs": ["triplane_features", "query_points"],
            "outputs": ["density", "rgb"],
        },
    ],
    "marchingCubesLocation": "host_side",
    "claimsPbr": False,
    "outputChannels": ["vertex_color"],
    "requiresWeightHashPins": True,
    "notes": "Sparse-decoder batching concepts inspired by Modelado (Apache-2.0); no third-party C# code vendored.",
}


def validate_onnx_source_repo(repo_id: str) -> None:
    """Allow only Sculpt's own export from pinned MIT TripoSR weights."""
    normalized = repo_id.strip().lower()
    for rejected in REJECTED_COMMUNITY_REEXPORTS:
        if rejected in normalized:
            raise ValueError(
                f"Rejected community ONNX re-export '{repo_id}': conflicting licence metadata "
                "(MIT card vs Stability Community License text) and unpinned provenance. "
                "Export directly from MIT stabilityai/TripoSR rev 5b521936 instead."
            )
    if normalized not in {UPSTREAM_MODEL_REPO.lower(), "sculpt-local-export"}:
        raise ValueError(
            f"Unapproved TripoSR ONNX source '{repo_id}'. Only '{UPSTREAM_MODEL_REPO}' "
            f"(rev {UPSTREAM_MODEL_REVISION}) or a hash-pinned 'sculpt-local-export' is permitted."
        )


def probe_onnx_directml_host() -> dict[str, Any]:
    """Probe local Python/ONNX Runtime DirectML availability truthfully."""
    machine = platform.machine().lower()
    is_win = sys.platform == "win32"
    py_amd64 = "amd64" in sys.version.lower() or "64 bit (amd64)" in sys.version.lower()
    is_arm64_host = machine in {"arm64", "aarch64"}

    ort_version: str | None = None
    providers: list[str] = []
    onnx_installed = False

    try:
        import onnxruntime as ort  # type: ignore[import-not-found]

        ort_version = getattr(ort, "__version__", None)
        providers = list(ort.get_available_providers())
    except Exception:
        ort_version = None

    try:
        import onnx  # noqa: F401  # type: ignore[import-not-found]

        onnx_installed = True
    except Exception:
        onnx_installed = False

    dml_available = "DmlExecutionProvider" in providers
    win_arm64_wheel_available = False  # Verified 0 win_arm64 onnxruntime-directml PyPI wheels.

    if is_win and is_arm64_host and not win_arm64_wheel_available:
        status = "blocked_missing_win_arm64_wheel"
        reason = (
            "No native win_arm64 onnxruntime-directml wheel is published upstream; "
            "x64-emulated Python cannot claim native ARM64 DirectML support."
        )
    elif not ort_version:
        status = "runtime_missing"
        reason = "onnxruntime is not installed in the active Python environment."
    elif not dml_available:
        status = "directml_unavailable"
        reason = f"onnxruntime {ort_version} lacks DmlExecutionProvider (available: {providers})."
    else:
        status = "compatible_unverified"
        reason = "DmlExecutionProvider detected; end-to-end TripoSR ONNX benchmark still required."

    return {
        "platform": sys.platform,
        "hostMachine": platform.machine(),
        "pythonVersion": sys.version.split()[0],
        "pythonIsX64": py_amd64,
        "emulatedX64OnArm64": bool(is_win and is_arm64_host and py_amd64),
        "onnxInstalled": onnx_installed,
        "onnxruntimeVersion": ort_version,
        "availableProviders": providers,
        "directmlAvailable": dml_available,
        "winArm64DirectmlWheelAvailable": win_arm64_wheel_available,
        "status": status,
        "reason": reason,
    }


def select_execution_provider(
    available_providers: list[str],
    *,
    requested: str = "directml",
    allow_cpu_fallback: bool = False,
) -> str:
    """Select an ORT execution provider without ever silently downgrading to CPU."""
    req = requested.strip().lower()
    if req == "directml":
        if "DmlExecutionProvider" in available_providers:
            return "DmlExecutionProvider"
        if allow_cpu_fallback and "CPUExecutionProvider" in available_providers:
            return "CPUExecutionProvider"
        raise RuntimeError(
            "DmlExecutionProvider is unavailable; Sculpt refuses to silently downgrade ONNX inference to CPU."
        )
    if req == "cpu":
        if not allow_cpu_fallback:
            raise ValueError("ONNX CPU execution requires explicit allow_cpu_fallback=True confirmation.")
        if "CPUExecutionProvider" in available_providers:
            return "CPUExecutionProvider"
        raise RuntimeError("CPUExecutionProvider is unavailable.")
    raise ValueError(f"Unsupported requested execution provider '{requested}'.")
