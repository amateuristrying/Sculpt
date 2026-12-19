# Pixal3D Auxiliary-Licence Audit & Subset Policy

**Status:** **HOLD / BLOCKED** (do not enable in default catalogue or mirror full repository)  
**Target candidate:** `TencentARC/Pixal3D` (TRELLIS.2 O-Voxel backbone, single-image subset)  
**Material claim:** `claimsPbr: false` (normal-map presence unverified; expected diffuse + metallic/roughness via `o-voxel`)

## 1. Summary of NOTICE vs `inference.py` Discrepancies

While Pixal3D's repository `LICENSE`, `NOTICE`, and Hugging Face card declare **MIT** terms, inspecting its inference and installation path surfaces unresolved auxiliary components omitted from `NOTICE`:

| Component | Source | In `NOTICE`? | Licence / Status | Required at inference? | Disposition |
|---|---|---|---|---|---|
| Pixal3D code & single-image weights | `TencentARC/Pixal3D` | Yes | MIT | Yes | Cleared pending SHA-256 subset pin |
| DINOv2 | `facebookresearch/dinov2` | Yes | Apache-2.0 | No | Listed in `NOTICE`, unused by default path |
| DINOv3 mirror | `camenduru/dinov3-vitl16-pretrain-lvd1689m` | **No** | Meta DINOv3 License | **Yes** | **Blocked (unresolved)** |
| MoGe-2 | `Ruicheng/moge-2-vitl` | **No** | Unknown (`NOTICE` cites MoGe v1 MIT) | No (bypassable via `--fov`) | **Blocked unless bypassed/verified** |
| `rembg` matting | Unspecified default model | **No** | Unknown | No (Sculpt supplies RGBA mask) | **Bypass required** |
| `nvdiffrast` | `NVlabs/nvdiffrast@v0.4.0` (via TRELLIS.2 env) | **No** | NVIDIA Source Code License (**Non-Commercial**) | **Yes** | **Blocked (non-commercial)** |
| `utils3d` release wheel | Unpinned GitHub release URL | **No** | MIT (missing hash pin) | **Yes** | **Blocked (supply-chain pin needed)** |
| `natten==0.21.0` | `SHI-Labs/NATTEN` | **No** | MIT (per-arch CUDA build) | **Yes** | Pin wheel digest per CUDA arch |

## 2. Single-Image Subset Rule

The upstream Hugging Face repository totals approximately **46 GB** across single-image and multi-view cascades. Sculpt's policy (`backend/sculpt_backend/pixal3d_audit.py` and `backend/engines/spikes/pixal3d.json`):

- **Never** mirrors the full 46 GB repository or multi-view cascades.
- Caps any single-image subset at **20 GB** and requires per-file SHA-256 pins before download.
- Blocks adoption automatically whenever any `requiredAtInference` component is not `cleared`.

## 3. Hardware & Re-Evaluation Gate

- Upstream `--low_vram` 1024 claims ~10–12 GB VRAM (standard ~18 GB), with **unmeasured CPU RAM** from stage offloading (assume 32 GB+ until measured).
- Re-evaluate only after: (1) resolving `nvdiffrast` NC / DINOv3 / `utils3d` pins, (2) locking single-image SHA-256 hashes, and (3) passing the frozen `sculpt-cross-engine-protocol-v1` benchmark on physical Linux x64 16–24 GB NVIDIA CUDA hardware.
