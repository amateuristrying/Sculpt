"""Tests for the v1.5.0 clean-room multi-view confidence-weighted solver spike."""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from sculpt_eval.multiview_solver import RegisteredViewObservation, evaluate_multiview_refinement


def test_rejects_backfacing_and_weak_keeps_unknown_and_bounds_displacement() -> None:
    vertices = [
        (0.0, 0.0, 0.0),  # front-facing, well observed
        (1.0, 0.0, 0.0),  # back-facing only -> must stay unknown
        (2.0, 0.0, 0.0),  # weak sample only -> must stay unknown
        (3.0, 0.0, 0.0),  # observed with oversized offset -> displacement bounded
    ]
    normals = [
        (0.0, 0.0, 1.0),
        (0.0, 0.0, -1.0),
        (0.0, 0.0, 1.0),
        (0.0, 0.0, 1.0),
    ]
    obs = [
        RegisteredViewObservation(
            view_name="front",
            camera_dir=(0.0, 0.0, 1.0),
            observed_depths={0: 0.02, 1: 0.5, 2: 0.4, 3: 0.5},
            observed_weights={0: 0.9, 1: 0.9, 2: 0.05, 3: 1.0},
            is_holdout=False,
        ),
        RegisteredViewObservation(
            view_name="right_holdout",
            camera_dir=(1.0, 0.0, 0.0),
            observed_depths={0: 0.01},
            observed_weights={0: 0.8},
            is_holdout=True,
        ),
    ]
    report = evaluate_multiview_refinement(
        vertices,
        normals,
        obs,
        max_displacement=0.05,
        has_cleared_multiview_engine=False,
    )
    assert report["decision"] == "defer"
    assert report["fitViews"] == ["front"]
    assert report["holdoutViews"] == ["right_holdout"]
    assert report["supportedVertexCount"] == 2
    assert report["unknownVertexCount"] == 2
    assert report["rejectedBackfacingSamples"] == 1
    assert report["rejectedWeakSamples"] == 1
    assert report["confidenceHeatmap"][1] is None
    assert report["confidenceHeatmap"][2] is None
    assert report["maxAppliedDisplacement"] <= 0.05
    assert report["sameCameraMetrics"]["fitMeanDepthErrorAfter"] < report["sameCameraMetrics"]["fitMeanDepthErrorBefore"]
