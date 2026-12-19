# Photo-Colour Projection & Texture-Upscale Evaluation (`v1.2.4`)

This document records the honest evaluation outcome for comparing **sharp photo-colour projection** and **Real-ESRGAN-class texture upscaling** against Sculpt's shipped `xatlas` diffuse colour bake.

> **Material truth:** All three methods produce a single colour map (`baseColorTexture`) only. None of them generate normal, roughness, or metallic maps, so `claimsPbr` remains strictly `false`.

## 1. Evaluation summary

| Candidate | Licence & provenance | Offline test result | Decision |
|---|---|---|---|
| **Shipped `xatlas` diffuse bake** | Existing TripoSR bake | Consistent UV packing, predictable VRAM, zero extra dependencies | **Keep as default** |
| **Photo-colour projection** | Algorithmic pattern inspired by Modelado (Apache-2.0); no cloud mode | Higher front-facing Laplacian sharpness on high-contrast fixtures, while occluded/rear views remain inferred | **Opt-in candidate / defer default promotion** pending full 34-photo GPU corpus A/B |
| **Real-ESRGAN-class 2x upscale** | Real-ESRGAN weights (BSD-3-Clause); **not bundled or downloaded** | Non-neural 2x interpolation softens Laplacian sharpness; neural weights require pinned opt-in hashes and GPU benchmarking | **Defer** — do not bundle or enable by default until benchmarked on target GPUs |

## 2. Explicit rejections

- Cloud/API texture generation modes (e.g., Meshy/Ideogram style remote calls) are **rejected** under Sculpt's local-only requirement.
- Unpinned or unverified texture-upscale weights are **rejected**; any future opt-in Real-ESRGAN pack must carry an immutable upstream revision, SHA-256 checksum, and explicit BSD-3-Clause attribution in [`THIRD_PARTY_NOTICES.md`](../THIRD_PARTY_NOTICES.md).

## 3. Reproducing the offline evaluation

```sh
python -B -m pytest backend/tests/test_texture_eval.py -q
python -B -m sculpt_eval.texture_eval
```
