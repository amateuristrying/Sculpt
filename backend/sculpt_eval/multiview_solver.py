"""Clean-room confidence-weighted multi-view refinement evaluation spike (`v1.5.0`).

Concepts only from no-licence prior art (no external source copied). Consumes
registered view observations (depth, mask, face_ids, normals, camera direction),
rejects back-facing and weak samples, tracks explicit per-vertex `unknown` regions,
applies displacement-bounded vertex refinement, and reports same-camera before/after
deltas so adoption decisions rest on measured evidence rather than speculation.
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from typing import Any


@dataclass(frozen=True)
class RegisteredViewObservation:
    view_name: str
    camera_dir: tuple[float, float, float]  # unit vector pointing toward the camera
    observed_depths: dict[int, float]  # vertex_index -> signed offset target along normal
    observed_weights: dict[int, float]  # vertex_index -> sample confidence in [0, 1]
    is_holdout: bool = False


def _dot(a: tuple[float, float, float], b: tuple[float, float, float]) -> float:
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def evaluate_multiview_refinement(
    vertices: list[tuple[float, float, float]],
    normals: list[tuple[float, float, float]],
    observations: list[RegisteredViewObservation],
    *,
    min_facing_dot: float = 0.15,
    min_sample_weight: float = 0.25,
    max_displacement: float = 0.05,
    has_cleared_multiview_engine: bool = False,
) -> dict[str, Any]:
    """Run displacement-bounded confidence-weighted refinement and evaluate same-camera deltas."""
    if len(vertices) != len(normals):
        raise ValueError("vertices and normals must have identical length")
    if max_displacement <= 0 or not math.isfinite(max_displacement):
        raise ValueError("max_displacement must be a positive finite float")

    fit_obs = [obs for obs in observations if not obs.is_holdout]
    holdout_obs = [obs for obs in observations if obs.is_holdout]

    n_verts = len(vertices)
    weighted_sum = [0.0] * n_verts
    weight_total = [0.0] * n_verts
    rejected_backfacing = 0
    rejected_weak = 0

    for obs in fit_obs:
        for vi, target_offset in obs.observed_depths.items():
            if not (0 <= vi < n_verts):
                continue
            facing = _dot(normals[vi], obs.camera_dir)
            if facing <= min_facing_dot:
                rejected_backfacing += 1
                continue
            raw_w = obs.observed_weights.get(vi, 0.0)
            if raw_w < min_sample_weight or not math.isfinite(raw_w):
                rejected_weak += 1
                continue
            eff_w = facing * raw_w
            weighted_sum[vi] += eff_w * target_offset
            weight_total[vi] += eff_w

    confidence_heatmap: list[float | None] = []
    displacements: list[float] = [0.0] * n_verts
    supported_count = 0
    unknown_count = 0

    for vi in range(n_verts):
        if weight_total[vi] <= 0.0:
            confidence_heatmap.append(None)  # Explicitly unknown — never passes!
            unknown_count += 1
            continue
        supported_count += 1
        conf = min(1.0, weight_total[vi] / max(1, len(fit_obs)))
        confidence_heatmap.append(round(conf, 4))
        raw_disp = weighted_sum[vi] / weight_total[vi]
        displacements[vi] = max(-max_displacement, min(max_displacement, raw_disp))

    def _mean_residual(obs_list: list[RegisteredViewObservation], apply_disp: bool) -> float | None:
        err_sum = 0.0
        err_count = 0
        for obs in obs_list:
            for vi, target_offset in obs.observed_depths.items():
                if not (0 <= vi < n_verts):
                    continue
                if _dot(normals[vi], obs.camera_dir) <= min_facing_dot:
                    continue
                w = obs.observed_weights.get(vi, 0.0)
                if w < min_sample_weight:
                    continue
                current = displacements[vi] if apply_disp else 0.0
                err_sum += abs(target_offset - current)
                err_count += 1
        if err_count == 0:
            return None
        return round(err_sum / err_count, 6)

    fit_before = _mean_residual(fit_obs, False)
    fit_after = _mean_residual(fit_obs, True)
    holdout_before = _mean_residual(holdout_obs, False)
    holdout_after = _mean_residual(holdout_obs, True)

    if not has_cleared_multiview_engine:
        decision = "defer"
        decision_reason = (
            "Synthetic solver spike verifies back-facing/weak rejection, displacement bounds, "
            "and explicit Unknown regions; production adoption is deferred until a licence-cleared "
            "multi-view engine/feeder (Pixal3D audit or VGGT) passes the frozen v1.3.0 corpus."
        )
    elif fit_before is not None and fit_after is not None and fit_after < fit_before:
        decision = "adopt_experimental"
        decision_reason = "Measured same-camera depth residual improved over baseline."
    else:
        decision = "reject"
        decision_reason = "Solver did not improve same-camera measured residual."

    return {
        "schemaVersion": 1,
        "decision": decision,
        "decisionReason": decision_reason,
        "fitViews": [obs.view_name for obs in fit_obs],
        "holdoutViews": [obs.view_name for obs in holdout_obs],
        "supportedVertexCount": supported_count,
        "unknownVertexCount": unknown_count,
        "supportedFraction": round(supported_count / n_verts, 4) if n_verts else 0.0,
        "unknownFraction": round(unknown_count / n_verts, 4) if n_verts else 0.0,
        "rejectedBackfacingSamples": rejected_backfacing,
        "rejectedWeakSamples": rejected_weak,
        "maxDisplacement": max_displacement,
        "maxAppliedDisplacement": round(max((abs(d) for d in displacements), default=0.0), 6),
        "sameCameraMetrics": {
            "fitMeanDepthErrorBefore": fit_before,
            "fitMeanDepthErrorAfter": fit_after,
            "holdoutMeanDepthErrorBefore": holdout_before,
            "holdoutMeanDepthErrorAfter": holdout_after,
        },
        "confidenceHeatmap": confidence_heatmap,
    }
