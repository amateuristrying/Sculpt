# Evaluation Corpus & Cross-Engine Benchmark Report

Sculpt evaluates local 3D reconstruction quality and reliability with repeatable, offline-first tests rather than marketing-only examples.

## 1. Preserved 34-Photo CC0 Baseline

- **Manifest:** [`backend/evaluation/photos.json`](../backend/evaluation/photos.json) (`sculpt-real-photos-v1`, SHA-256 `4c715370a3587525d810fa979fa1d4f7363ce411bd041a1891f75fc906e17580`)
- **Coverage:** 34 independently sourced Wikimedia Commons CC0 photographs across shoes, mugs, toys, plants, tools, furniture, food, reflective metal, transparent glass, and clutter.
- **Provenance policy:** Every photo keeps its pinned source URL, CC0 license evidence, dimensions, and exact byte SHA-256. Source bytes are never re-encoded or silently replaced.

## 2. Expanded Synthetic Edge-Case Stress Corpus

To test failure modes without downloading non-CC0 assets, `backend/sculpt_eval/edge_corpus.py` (`python backend/evaluate.py edge-fixtures`) and `backend/benchmarks/prepare_edge_cases.py` generate a deterministic local stress manifest (`sculpt-edge-cases-v1`) covering:

- `rigid-isolated` — simple isolated rigid object
- `organic-lobed` — organic multi-lobed silhouette
- `thin-structures` — thin handle, legs, and stem geometry
- `transparent-reflective` — translucent surface with specular streak
- `concave-holes` — ring concavity / through-hole
- `occluded-subject` — partially occluded foreground
- `cluttered-background` — high-frequency background clutter
- `multi-object-failure` — two separate objects (plus `keep-background-multi` with background preservation)
- `extreme-viewpoint-lighting` — dark backdrop with steep directional rim lighting
- `empty-alpha` — fully transparent input expected to reject cleanly with an error

## 3. Recorded Benchmark & Evaluation Evidence

Every measurement below is tied to its recorded run file and hardware target. Unrun engine/platform combinations remain explicitly **Pending target hardware** and are never extrapolated.

| Engine | Revision / Pin | Target Hardware & OS | Backend / Precision | Corpus / Scope | Succeeded / Attempted | Median / p95 Latency | Peak Memory | Materials & Export | Recorded Evidence |
|---|---|---|---|---|---|---|---|---|---|
| TripoSR | `5b521936` (`runtime-spec.json` v2) | Apple M4, 16 GB unified memory, macOS (`Darwin 25.5.0`) | MPS / `fp16` | 34 CC0 photos (`Draft` 96) | 34 / 34 | 9.90 s median worker (8.46–24.09 s range) | 4,010.0 MB max RSS | Vertex color GLB (`claimsPbr: false`), 34/34 watertight | [`baseline-m4-2026-09-17.json`](../backend/evaluation/baseline-m4-2026-09-17.json), [`FINDINGS.md`](../backend/evaluation/FINDINGS.md) |
| TripoSR | `5b521936` (`runtime-spec.json` v2) | Apple M4, 16 GB unified memory, macOS (`Darwin 25.5.0`) | MPS / `fp16` | 34 CC0 photos (`Balanced` 128) | 34 / 34 | 11.20 s median worker (8.43–17.61 s range) | 4,022.6 MB max RSS | Vertex color GLB (`claimsPbr: false`), 34/34 watertight, mean frozen-mask IoU 0.8211 | [`baseline-m4-2026-09-17.json`](../backend/evaluation/baseline-m4-2026-09-17.json), [`FINDINGS.md`](../backend/evaluation/FINDINGS.md) |
| TripoSR | `5b521936` | Apple M4, 16 GB unified memory | MPS + CPU refine | 12 starter + synthetic stress cases | 11 / 11 mesh + 1 / 1 expected error | 8–15 s end-to-end | 3.6–4.1 GB max RSS | Exposed hand/occluder/multi-object/keep-background failure modes | [`measurements-2026-09-15.json`](../backend/benchmarks/measurements-2026-09-15.json) |
| U2Net vs BiRefNet (masks) | Pinned ONNX (`u2net.onnx` vs `BiRefNet`) | Apple M4 / CPU worker | CPU / `fp32` | 34 CC0 photos | 34 / 34 | 1.20 s (U2Net) vs 19.35 s (BiRefNet) | Recorded per-case | U2Net retained as default; manual brush correction supported | [`foreground-masks.md`](foreground-masks.md), [`mask-models-cpu-2026-09-25.json`](../backend/evaluation/mask-models-cpu-2026-09-25.json) |
| Community `trellis.cpp` (`ss_decode` stage probe) | `7c600c6` (`ilintar/trellis2-gguf` Q4) | Snapdragon X Plus (`X1P42100`, 8 Oryon cores, 16 GB RAM), Windows 11 ARM64 | Native `0xaa64` CPU / Q4 GGUF | Single-stage `q4/ss_dec.gguf` (`16^3 -> 64^3` Conv3D) & `post-replay` GLB | Stage binaries passed; full 10-model pipeline gated (`32 GB+` RAM) | 7.382 s (`ss_decode`), 0.125–0.352 s (`trellis-smoke`) | 773.8 MB peak RSS (`ss_decode`, `~5.3x` weights) | `baseColorTexture` + `metallicRoughnessTexture` (no normal map; `claimsPbr: false`) | [`trellis-cpp-evaluation.md`](trellis-cpp-evaluation.md), [`snapdragon-arm64.md`](snapdragon-arm64.md) |
| TripoSR | `5b521936` (`cu126`) | Windows x64 + NVIDIA GPU (6 GB+ VRAM) | CUDA / `fp16` | Full 34-photo + edge-case corpus | Pending target hardware | Pending target hardware | Pending target hardware | Experimental / unverified | [`windows-shell.md`](windows-shell.md) |
| TripoSR | `5b521936` (`cu126`) | Ubuntu 22.04 x64 + NVIDIA GPU (6 GB+ VRAM) | CUDA / `fp16` | Full 34-photo + edge-case corpus | Pending target hardware | Pending target hardware | Pending target hardware | Experimental / unverified | [`linux-shell.md`](linux-shell.md) |
| Official `TRELLIS.2` | `75fbf01` (`TRELLIS.2-4B`) | Linux x64 + NVIDIA GPU (24 GB+ VRAM) | CUDA / `bf16`+`fp16` | Full 34-photo + edge-case corpus | Pending target hardware | Pending target hardware | Pending target hardware | `baseColorTexture` + `metallicRoughnessTexture` (`claimsPbr: false`) | [`engine-architecture.md`](engine-architecture.md) |

## 4. Human-Review Rubric & Report Generation

Automated silhouette IoU alone never defines 3D quality. When evaluating a candidate engine or preset, run `benchmark-report` to collect both automated metrics (median/p95 latency, peak RSS/VRAM, failure rate, cancellation count, mesh counts, degenerate triangles, watertightness, texture resolution, multi-view renders) and the 7-dimension human-review rubric (`1–5` scale, keeping unreviewed cases explicitly `pending`):

1. `shapeFidelity` — broad silhouette and proportion match
2. `viewConsistency` — coherence across `+0° / +90° / +180° / +270°` renders
3. `unseenSurfacePlausibility` — reasonable back/side inference
4. `thinFeaturePreservation` — retention of handles, legs, stems, and thin parts
5. `textureFidelity` — color/albedo sharpness and absence of baking seams
6. `downstreamEditingEase` — clean component structure and export usability in Blender
7. `overallUsefulness` — whether the asset serves as a practical starting mesh

```sh
python backend/evaluate.py edge-fixtures --output backend/outputs/edge-fixtures
python backend/evaluate.py benchmark-report \
  --run backend/outputs/eval-run-a \
  --run backend/outputs/eval-run-b \
  --output backend/outputs/benchmark-report \
  --render-multiview
```

## 5. Frozen Cross-Engine Promotion Protocol (`v1.3.0`)

Before running any candidate engine against `triposr`, acceptance thresholds are pre-registered in [`backend/evaluation/benchmark-protocol-v1.json`](../backend/evaluation/benchmark-protocol-v1.json) (`sculpt-cross-engine-protocol-v1`, SHA-256 `f80d4e473cc568e80e7d1e888fb684a7655547f05d1ec02e86531b980b409512`) and enforced by [`backend/sculpt_eval/protocol.py`](../backend/sculpt_eval/protocol.py):

- **Corpora:** Frozen 34-photo CC0 baseline (`sculpt-real-photos-v1`, SHA-256 `4c715370a3587525d810fa979fa1d4f7363ce411bd041a1891f75fc906e17580`) plus `sculpt-edge-cases-v1` with identical Sculpt masks supplied to every engine.
- **Measurement rules:** Minimum `3` repeats per case (cold + warm), median/p95 latency, peak VRAM + RAM, failure rate, `3/3` cancellation process-tree kills, zero network during inference, SHA-256-pinned install/repair/remove, and Blender re-import (plus slicer check for print formats).
- **Blind human gate:** Candidate must strictly beat `triposr` on median `overallUsefulness` (`>= 2` independent blind raters) in its target stratum without increasing failure rate.
- **PBR gate:** `claimsPbr` stays `false` unless inspected GLB channels contain valid colour + `normal` + `roughness` + `metallic`.
- **Current decisions:** See [engine-promotion-v1.3.md](engine-promotion-v1.3.md). Unrun GPU targets remain explicitly **Pending target hardware**.
