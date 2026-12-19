# Cross-Engine Promotion Decisions & Licence Register (`v1.3`)

Evaluated against the frozen benchmark protocol [`backend/evaluation/benchmark-protocol-v1.json`](../backend/evaluation/benchmark-protocol-v1.json) (`sculpt-cross-engine-protocol-v1`, SHA-256 `f80d4e473cc568e80e7d1e888fb684a7655547f05d1ec02e86531b980b409512`).  
Machine-readable decisions live in [`backend/evaluation/v1.3-promotion-decisions.json`](../backend/evaluation/v1.3-promotion-decisions.json).

**Live default catalogue remains unchanged:** `triposr`, `trellis-2`, `trellis-cpp` (plus built-in procedural `demo`). All three declare `claimsPbr: false`.

| Candidate | Decision | Status / Blocker | Listed in live catalogue? | `claimsPbr` |
|---|---|---|---|---|
| **TripoSG** (`VAST-AI/TripoSG`) | **HOLD (Experimental spike)** | MIT/MIT clean; `briaai/RMBG-1.4` hard-bypassed by Sculpt masks (`backend/triposg_worker.py`). Pending physical 8–12 GB CUDA benchmark vs TripoSR (shape-only output). | No (`backend/engines/spikes/triposg.json`) | `false` |
| **Pixal3D** (`TencentARC/Pixal3D`) | **HOLD (Blocked)** | Aux-licence audit unresolved: DINOv3 mirror, MoGe-2, unspecified `rembg`, `nvdiffrast` NC, unpinned `utils3d`; 46 GB full-repo mirror refused. See [pixal3d-licence-audit.md](pixal3d-licence-audit.md). | No (`backend/engines/spikes/pixal3d.json`) | `false` |
| **Stable Fast 3D (SF3D)** | **Defer (Licence-blocked)** | Stability AI Community License (enterprise licence > US$1M/yr revenue) and HF-gated download incompatible with Sculpt's uncredentialed downloader and MIT catalogue. | No | `false` |
| **Hunyuan3D-2.1 / MLX** | **Defer (Licence-blocked)** | Tencent Hunyuan 3D 2.1 Community License excludes EU, UK, and South Korea, plus >1M MAU clause; Sculpt descriptors lack territory gating. | No | `false` |
| **Step1X-3D** | **Defer (Low value)** | Apache-2.0, but 27–29 GB VRAM (~152 s/50 steps) and albedo-only duplicates the TRELLIS.2 tier at higher cost; SDXL texture aux chain needs audit. | No | `false` |
| **TripoSR ONNX (DirectML)** | **HOLD (Blocked on ARM64; Pending x64)** | Community re-exports rejected (conflicting MIT/Stability metadata). Host probe confirms no native `win_arm64` `onnxruntime-directml` wheel. See [triposr-onnx-investigation.md](triposr-onnx-investigation.md). | No | `false` |
| **OpenLRM / LRM** | **Reject** | CC-BY-NC 4.0 weights prohibit commercial use. | No | `false` |
| **Zero123++ / InstantMesh / CRM / LGM / Wonder3D** | **Reject** | CC-BY-NC feeders, `nvdiffrast` NC, pickle checkpoints, Gaussian-primary output, or stale 2023–2024 dependency stacks. | No | `false` |
| **Cloud APIs (Tripo / Meshy / Rodin)** | **Reject** | Violate Sculpt's local-only processing and zero-upload requirement. | No | `false` |

## Promotion Invariant

No candidate enters or is promoted in the live catalogue unless:
1. Per-component licence audit clears (code, weights, and inference-time auxiliary deps).
2. Paired physical-hardware runs on the frozen 34-photo CC0 + edge corpus show strictly higher median blind A/B `overallUsefulness` (`>= 2` raters) without increasing failure rate.
3. 3/3 cancellations kill the process tree cleanly, zero network traffic occurs during inference, clean install/repair/remove passes from SHA-256 pins, and Blender re-import passes.
4. `claimsPbr` stays `false` unless inspected GLB channels contain valid colour + `normal` + `roughness` + `metallic`.
