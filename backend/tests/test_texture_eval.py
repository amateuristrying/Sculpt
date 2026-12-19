"""Unit tests for offline photo-colour projection & texture-upscale evaluation."""
from __future__ import annotations

from sculpt_eval.texture_eval import (
    bicubic_like_upscale_2x,
    compute_image_stats,
    evaluate_texture_candidates,
)


def _checker(size: int, hi: int, lo: int):
    return [
        [(hi, hi, hi) if (x + y) % 2 == 0 else (lo, lo, lo) for x in range(size)]
        for y in range(size)
    ]


def test_compute_image_stats_distinguishes_sharp_from_flat() -> None:
    flat = _checker(8, 128, 128)
    sharp = _checker(8, 240, 20)
    _, _, flat_luma, flat_sharp, flat_edge = compute_image_stats(flat)
    _, _, _, sharp_sharp, sharp_edge = compute_image_stats(sharp)
    assert abs(flat_luma - 128.0) < 0.01
    assert flat_sharp == 0.0
    assert flat_edge == 0.0
    assert sharp_sharp > 1000.0


def test_evaluate_texture_candidates_never_claims_pbr_and_defers_unbundled_esrgan() -> None:
    baseline = _checker(8, 180, 100)
    projected = _checker(8, 250, 10)
    report = evaluate_texture_candidates(baseline, projected)
    assert report["claimsPbr"] is False
    by_name = {c["method"]: c for c in report["candidates"]}
    assert by_name["xatlas_diffuse_bake"]["decision"] == "keep_default"
    assert by_name["photo_colour_projection"]["decision"] == "opt_in_candidate"
    assert by_name["texture_upscale_2x_reference"]["decision"] == "defer_pending_gpu_corpus"
    for item in report["candidates"]:
        assert item["claims_pbr"] is False
        assert item["channels"] == ("baseColorTexture",)

    up = bicubic_like_upscale_2x(baseline)
    assert len(up) == 16 and len(up[0]) == 16
