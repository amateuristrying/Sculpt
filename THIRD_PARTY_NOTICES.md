# Third-Party Notices & License Matrix

Sculpt's own application code is licensed under the **MIT License** ([`LICENSE`](LICENSE)).  
Third-party model code, model weights, Python packages, Rust crates, npm dependencies, and native libraries retain their own upstream licenses and terms.

## 1. Local Inference Engines & Weights

| Engine ID | Adapter / Source | Source Code License | Weight / Model License | Key Auxiliary Dependency Licenses & Commercial Notes |
|---|---|---|---|---|
| `triposr` | [`VAST-AI-Research/TripoSR`](https://github.com/VAST-AI-Research/TripoSR) (`107cefd`) | MIT | MIT (`stabilityai/TripoSR`, rev `5b521936`) | `facebook/dino-vitb16` (Apache-2.0); `rembg` / `u2net.onnx` (MIT); optional texture baking uses `xatlas-python`, `xatlas`, `fast-simplification`, `robin-map` (MIT) and `pybind11`/`nanobind` (BSD-3-Clause) — full texts in [`backend/TEXTURE-NOTICES.txt`](backend/TEXTURE-NOTICES.txt). |
| `trellis-2` | [`microsoft/TRELLIS.2`](https://github.com/microsoft/TRELLIS.2) (`75fbf01`) — opt-in Linux x64 CUDA experiment | MIT | MIT (`microsoft/TRELLIS.2-4B` `af44b45f` + `TRELLIS-image-large` `25e0d31f`) | `nvdiffrast@v0.4.0` carries the **NVIDIA Source Code License (Non-Commercial)**; `briaai/RMBG-2.0` carries **CC-BY-NC 4.0** (avoided when Sculpt supplies pre-masked RGBA inputs); `dinov3` carries the **Meta DINOv3 License**. Review upstream terms before commercial distribution. |
| `trellis-cpp` | [`pwilkin/trellis.cpp`](https://github.com/pwilkin/trellis.cpp) (`7c600c6`) — opt-in community C++/GGML adapter | MIT | MIT (`ilintar/trellis2-gguf` Q4 `a57397bd`, converted from TRELLIS.2-4B) + Meta DINOv3 License (`dinov3.gguf`) | `ggml`, `cgltf`, `cpp-httplib`, `fqms`, `meshoptimizer`, `xatlas`, `ZhengPeng7/BiRefNet` (MIT); `stb` (MIT/Unlicense); optional `libwebp` (BSD-3-Clause). Review Meta DINOv3 license before commercial use. |
| `demo` | Built-in procedural `Workspace Demo` (`src/geometry/sculpture.ts`) | MIT (Sculpt) | None (no model weights) | Built into the Sculpt workspace; explicitly labelled `DEMO` and never presented as AI inference. |

## 2. Application Stack & Locked Dependencies

Complete machine-readable component inventories and SHA-256 digests are generated offline via `npm run sbom:generate` (`scripts/generate-sbom.mjs`) from:

- **Frontend / Node (`package-lock.json`):** React, Three.js / `@react-three/fiber` / `@react-three/drei`, Lucide icons, `@tauri-apps/api`, TypeScript, Vite, Vitest, Playwright.
- **Rust / Tauri (`src-tauri/Cargo.lock`):** Tauri 2, `tauri-plugin-dialog`, `serde` / `serde_json`, `tokio`, `base64`, `sha2`, `uuid`, `image`, `libc`.
- **Python Runtimes (`backend/requirements.lock`, `backend/requirements.windows-cuda.lock`, `backend/requirements.linux-cuda.lock`):** All runtime packages are pinned to exact versions and `--hash=sha256:...` digests; `uv` (`0.10.10`, MIT/Apache-2.0) installs with `--require-hashes` after SHA-256 verification of the downloaded `uv` archive.

## 3. Additional Reference Patterns & Optional Model Policies

| Component | Source / License | Scope & Restrictions |
|---|---|---|
| Relief Mode depth policy | `depth-anything/Depth-Anything-V2-Small-hf` (**Apache-2.0**) | Only the **Small** checkpoint is permitted. **Base** and **Large** checkpoints carry CC-BY-NC 4.0 terms and are hard-refused in code (`backend/sculpt_backend/relief.py`, `src-tauri/src/harness/relief.rs`). Weights are not bundled. |
| PLY / 3MF / print toolbelt / relief patterns | Modelado (**Apache-2.0**) | Clean pure-Rust / pure-Python implementations inspired by Modelado's local print-prep and export workflow. Cloud/API modes are excluded. |
| Hash-bound visual-review gate concept | `threejs-sculpt-dna` (**MIT**) | Concept reference for mesh-hash-bound review checklists and fixed-camera capture evidence. Procedural codegen and hosted vision paths are excluded. |
| Texture upscaling (deferred evaluation) | Real-ESRGAN (**BSD-3-Clause**) | Documented for future opt-in evaluation only; weights are **not** bundled or downloaded by default. |
| TripoSG (experimental spike, not in default catalogue) | [`VAST-AI-Research/TripoSG`](https://github.com/VAST-AI-Research/TripoSG) (**MIT** code & weights) | `briaai/RMBG-1.4` (non-commercial) is hard-refused/bypassed via Sculpt masks. DINOv2 and diffusers-derived code are Apache-2.0. |
| Pixal3D (blocked gated spike, not in default catalogue) | [`TencentARC/Pixal3D`](https://github.com/TencentARC/Pixal3D) (**MIT** card; aux audit unresolved) | Adoption blocked pending review of `camenduru/dinov3-vitl16-pretrain-lvd1689m` (Meta DINOv3), `Ruicheng/moge-2-vitl`, `rembg`, `nvdiffrast` (NC), and unpinned `utils3d`. |
| TripoSR ONNX (investigation only) | Sculpt-owned export contract from `stabilityai/TripoSR` (**MIT**, `5b521936`) | Community re-exports (`brodatech/triposr-onnx`, `heliosoph/triposr-onnx`) rejected due to conflicting licence metadata. Sparse-decoder concepts noted from Modelado (Apache-2.0). |
| Excluded / licence-blocked engines (not listed or downloaded) | SF3D (Stability Community License, US$1M clause, HF-gated); Hunyuan3D-2.1/MLX (Tencent licence excluding EU/UK/South Korea, >1M MAU); OpenLRM / Zero123++ (CC-BY-NC 4.0) | Excluded from the live MIT catalogue pending human legal/product review (or permanently rejected for non-commercial / cloud-API paths). |
| Typed operations catalogue pattern | Clean-room registry (inspired by SculptForge GPL-3.0-or-later and Modly MIT manifest ideas) | Zero GPL source, grammars, or examples copied or linked. All definitions compiled in; remotely downloaded executable descriptors are forbidden. |
| Headless local CLI contract pattern | Modelado (**Apache-2.0**) | Clean pure-Rust `sculpt-cli` (`health`, `models`, `ops`, `generate`, `inspect`, `export`, `turnaround-fit`). All `cloud`, upload, and telemetry paths are excluded and refused. |
| Per-view fit report & holdout contract | `image-to-sculpt` (**MIT**) | Metric/holdout evaluation contract adapted in pure Rust (`src-tauri/src/harness/fit_report.rs`). All remote FAL/API calls are excluded. |
| Turnaround-sheet split & fit contract | `mytripo_public` (**CC0-1.0**, courtesy citation) | Foreground-gap panel splitting and silhouette-fit contract in pure Rust (`src-tauri/src/harness/turnaround.rs`). External `claude` CLI and `codex` generation are excluded. |
| Brush correction design | Clean-room only (concepts only from no-licence / GPL-3.0 prior art) | Zero external source copied; SHA-bound stale-stroke rejection, bounded delta undo, and preflight caps implemented from scratch (`src-tauri/src/harness/brush.rs`). |
| Multi-view confidence-weighted solver spike | Clean-room only (concepts only from no-licence prior art) | Zero external source copied; synthetic evaluation spike (`backend/sculpt_eval/multiview_solver.py`) remains deferred pending a licence-cleared multi-view engine. |
| Resumable per-object stage-cache pattern | WorldSculpt (**Apache-2.0**, original staging concepts only) | Implemented in pure Rust (`src-tauri/src/harness/scene_stage.rs`). Pixal3D base and DINOv3 weights are explicitly excluded from any Apache-2.0 claim. |
