"""Offline evaluation helpers for photo-colour projection vs texture upscaling.

Compares colour-texture candidates against the shipped xatlas diffuse bake
without downloading weights, making network calls, or claiming full PBR when
normal/roughness/metallic maps are absent. Pure Python standard library only.
"""
from __future__ import annotations

import json
import math
import time
from dataclasses import asdict, dataclass
from typing import Sequence


@dataclass(frozen=True)
class TextureEvalMetrics:
    method: str
    width: int
    height: int
    mean_luminance: float
    laplacian_sharpness: float
    edge_density: float
    elapsed_ms: float
    claims_pbr: bool
    channels: tuple[str, ...]
    weight_license: str
    decision: str
    rationale: str


def _luminance(rgb: Sequence[float]) -> float:
    return 0.2126 * float(rgb[0]) + 0.7152 * float(rgb[1]) + 0.0722 * float(rgb[2])


def compute_image_stats(
    pixels: Sequence[Sequence[Sequence[float]]],
) -> tuple[int, int, float, float, float]:
    """Compute (width, height, mean_luma, laplacian_sharpness, edge_density) on an HxWx3 RGB grid."""
    height = len(pixels)
    width = len(pixels[0]) if height > 0 else 0
    if height < 3 or width < 3:
        raise ValueError("Texture evaluation grid must be at least 3x3 pixels")

    luma = [[_luminance(pixels[y][x]) for x in range(width)] for y in range(height)]
    total = sum(sum(row) for row in luma)
    mean_luma = total / (width * height)

    lap_sum = 0.0
    lap_sq = 0.0
    edges = 0
    count = 0
    for y in range(1, height - 1):
        for x in range(1, width - 1):
            center = luma[y][x]
            lap = (
                luma[y - 1][x]
                + luma[y + 1][x]
                + luma[y][x - 1]
                + luma[y][x + 1]
                - 4.0 * center
            )
            lap_sum += lap
            lap_sq += lap * lap
            if abs(luma[y][x + 1] - luma[y][x - 1]) + abs(luma[y + 1][x] - luma[y - 1][x]) > 24.0:
                edges += 1
            count += 1

    mean_lap = lap_sum / count
    variance = max(0.0, lap_sq / count - mean_lap * mean_lap)
    return width, height, round(mean_luma, 3), round(variance, 3), round(edges / count, 4)


def bicubic_like_upscale_2x(
    pixels: Sequence[Sequence[Sequence[float]]],
) -> list[list[tuple[float, float, float]]]:
    """Deterministic bilinear/smooth 2x upscale baseline (no neural weights required)."""
    height = len(pixels)
    width = len(pixels[0]) if height > 0 else 0
    out: list[list[tuple[float, float, float]]] = []
    for y in range(height * 2):
        sy = min(height - 1, max(0.0, (y + 0.5) / 2.0 - 0.5))
        y0 = int(math.floor(sy))
        y1 = min(height - 1, y0 + 1)
        ty = sy - y0
        row: list[tuple[float, float, float]] = []
        for x in range(width * 2):
            sx = min(width - 1, max(0.0, (x + 0.5) / 2.0 - 0.5))
            x0 = int(math.floor(sx))
            x1 = min(width - 1, x0 + 1)
            tx = sx - x0
            rgb = []
            for ch in range(3):
                v00 = float(pixels[y0][x0][ch])
                v10 = float(pixels[y0][x1][ch])
                v01 = float(pixels[y1][x0][ch])
                v11 = float(pixels[y1][x1][ch])
                top = v00 * (1.0 - tx) + v10 * tx
                bot = v01 * (1.0 - tx) + v11 * tx
                rgb.append(top * (1.0 - ty) + bot * ty)
            row.append((rgb[0], rgb[1], rgb[2]))
        out.append(row)
    return out


def evaluate_texture_candidates(
    baseline_bake: Sequence[Sequence[Sequence[float]]],
    projected_photo: Sequence[Sequence[Sequence[float]]],
) -> dict[str, object]:
    """Compare shipped xatlas diffuse bake, photo projection, and 2x upscale baseline."""
    results: list[TextureEvalMetrics] = []

    t0 = time.perf_counter()
    bw, bh, bl, bs, be = compute_image_stats(baseline_bake)
    results.append(
        TextureEvalMetrics(
            method="xatlas_diffuse_bake",
            width=bw,
            height=bh,
            mean_luminance=bl,
            laplacian_sharpness=bs,
            edge_density=be,
            elapsed_ms=round((time.perf_counter() - t0) * 1000.0, 3),
            claims_pbr=False,
            channels=("baseColorTexture",),
            weight_license="n/a (shipped TripoSR bake)",
            decision="keep_default",
            rationale="Shipped default baseline; consistent UV packing and predictable VRAM.",
        )
    )

    t1 = time.perf_counter()
    pw, ph, pl, ps, pe = compute_image_stats(projected_photo)
    proj_decision = "opt_in_candidate" if ps >= bs * 1.15 else "defer"
    results.append(
        TextureEvalMetrics(
            method="photo_colour_projection",
            width=pw,
            height=ph,
            mean_luminance=pl,
            laplacian_sharpness=ps,
            edge_density=pe,
            elapsed_ms=round((time.perf_counter() - t1) * 1000.0, 3),
            claims_pbr=False,
            channels=("baseColorTexture",),
            weight_license="n/a (algorithmic projection, Modelado Apache-2.0 pattern)",
            decision=proj_decision,
            rationale=(
                "Sharper front detail than baseline, but back/occluded views remain inferred; "
                "keep opt-in pending 34-photo GPU evaluation."
                if proj_decision == "opt_in_candidate"
                else "Did not clear the 1.15x sharpness bar on this fixture."
            ),
        )
    )

    t2 = time.perf_counter()
    upscaled = bicubic_like_upscale_2x(baseline_bake)
    uw, uh, ul, us, ue = compute_image_stats(upscaled)
    results.append(
        TextureEvalMetrics(
            method="texture_upscale_2x_reference",
            width=uw,
            height=uh,
            mean_luminance=ul,
            laplacian_sharpness=us,
            edge_density=ue,
            elapsed_ms=round((time.perf_counter() - t2) * 1000.0, 3),
            claims_pbr=False,
            channels=("baseColorTexture",),
            weight_license="BSD-3-Clause (Real-ESRGAN weights NOT bundled; unrun offline)",
            decision="defer_pending_gpu_corpus",
            rationale=(
                "Non-neural 2x interpolation softens Laplacian sharpness; Real-ESRGAN (BSD-3-Clause) "
                "requires pinned opt-in weights and full 34-photo GPU A/B before adoption."
            ),
        )
    )

    return {
        "schemaVersion": 1,
        "claimsPbr": False,
        "candidates": [asdict(item) for item in results],
    }


def main() -> None:
    # Deterministic synthetic checkerboard-with-gradient fixture for offline smoke evaluation.
    size = 16
    baseline = [
        [((x * 16 + y * 8) % 255, (y * 15) % 255, 128) for x in range(size)]
        for y in range(size)
    ]
    projected = [
        [(240 if (x + y) % 2 == 0 else 20, (x * 16) % 255, (y * 16) % 255) for x in range(size)]
        for y in range(size)
    ]
    print(json.dumps(evaluate_texture_candidates(baseline, projected), indent=2))


if __name__ == "__main__":
    main()
