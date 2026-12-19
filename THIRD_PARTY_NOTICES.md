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
