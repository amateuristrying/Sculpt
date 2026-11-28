# Community `trellis.cpp` Evaluation Report

> **Distinction notice:** `trellis.cpp` is a **separate community C++/GGML implementation** maintained by Piotr Wilkin (`pwilkin/trellis.cpp`). It is **not** the official Microsoft TRELLIS.2 Python application or runtime (`microsoft/TRELLIS.2`).

## 1. Pinned source, GGUF weights, and licence audit

| Component | Repository / Source | Pinned Revision | Licence | Notes |
|---|---|---|---|---|
| Runtime & C++ pipeline | `https://github.com/pwilkin/trellis.cpp` | `7c600c64b547fddb989c66df0b1cb045add788ed` (`v0.8.1` + M7 commits) | `MIT` | Native C++/GGML CLI (`trellis-cli`) and HTTP server (`trellis-server`) |
| Tensor backend submodule | `https://github.com/pwilkin/ggml` (`branch: trellis`) | `f8697b33795db2ee6a2569b40853ca6aaa69f9b9` | `MIT` | Vendored `thirdparty/ggml` |
| Bundled C/C++ helpers | `cgltf`, `cpp-httplib`, `fqms`, `meshoptimizer`, `xatlas`, `stb` | Vendored in `pwilkin/trellis.cpp@7c600c6` | `MIT` (`stb` MIT/Unlicense) | Optional `libwebp` (`v1.5.0`, `BSD-3-Clause`) when `-DTRELLIS_WEBP=ON` |
| Q4 GGUF weights | `https://huggingface.co/ilintar/trellis2-gguf` | `a57397bd3d351599d9729fc144b3f87c3f87d65b` | `other` (card metadata) | 10 Q4 `.gguf` files totaling `6,546,263,488` bytes (`~6.55 GB`), each SHA-256 pinned in `backend/engines/trellis-cpp.json` |
| Upstream source weights | `microsoft/TRELLIS.2-4B`, `timm/vit_large_patch16_dinov3.lvd1689m`, `ZhengPeng7/BiRefNet` | Referenced by `ilintar/trellis2-gguf` | TRELLIS.2 & BiRefNet: `MIT`; DINOv3: Meta DINOv3 Licence | Review DINOv3 upstream licence terms before commercial redistribution |

## 2. Host environment & build matrix

Evaluation host:
- **OS / Build:** Windows 11 Pro ARM64 (`10.0.26200`)
- **CPU / RAM:** `Snapdragon(R) X Plus - X1P42100 - Qualcomm(R) Oryon(TM) CPU` (8 cores), `15,983 MiB` (`~16 GB`) total RAM (`3,284 MiB` free during check)
- **GPU:** `Qualcomm(R) Adreno(TM) X1-45 GPU` (Vulkan 1.3.351 ICD present at runtime, no LunarG `C:\VulkanSDK` / `glslc` installed; no `HEXAGON_SDK_ROOT` installed)
- **Compilers:** Visual Studio 2022 Build Tools (`MSVC 14.44.35207` ARM64) + LLVM `Clang 19.1.5` (`arm64-pc-windows-msvc`) + CMake + Ninja

### Backend build & support status

| OS / Arch | Backend | Built on Host | Upstream Binary | Sculpt Status | Reason / Blocker |
|---|---|---|---|---|---|
| Windows `arm64` | `CPU` | **Yes** (`Clang 19.1.5`, `-DTRELLIS_WEBP=OFF`) | No | **Experimental** (gated at `32 GB+` RAM / `8 GB+` free RAM / `8+` cores + explicit CPU confirmation; **InsufficientResources / Unavailable** on 16 GB host) | Builds and runs GGUF/postprocess tools natively (`0xaa64`), but full 10-model CPU inference is slow and exceeds 16 GB free-RAM headroom |
| Windows `arm64` | `Vulkan` | **No** | No | **Unsupported / Unavailable** | `C:\VulkanSDK` (`glslc` + `Vulkan::Vulkan`) is absent on host; unbuilt and untested on Adreno X1-45 |
| Windows `arm64` | `Hexagon HTP` | **No** | No | **Unsupported / Unavailable** | `HEXAGON_SDK_ROOT` (`hexagon-sdk`) and signed HTP ops libraries absent; unbuilt and untested |
| Windows `x86_64` | `CUDA` / `Vulkan` | **No** | Yes (`v0.8.1` release zips) | **Experimental / unverified** | No Windows x64 NVIDIA/AMD GPU host available locally |
| Linux `x86_64` | `CUDA` / `Vulkan` | **No** | Yes (`v0.8.1` release tarballs) | **Experimental / unverified** | Host WSL2 `Ubuntu-22.04` is `aarch64` without NVIDIA GPU passthrough or Vulkan SDK |
| macOS `arm64` | `Metal` | **No** | No | **Experimental / unverified** | No macOS host locally; requires local CMake build (`trellis.cpp` README reports M5 Metal run externally) |
| Any other OS / `ROCm` / generic `CPU` | — | **No** | `ROCm` x64 only | **Unsupported / Unavailable** | Untested backend combinations remain unavailable |

> **Upstream compile finding (ARM64 Clang + MSVC STL):** Building the default all-targets graph hit a missing `#include <string>` error in `tools/mesh_quad_matching/select_uv_overlap_cover.cpp:12` (`std::stoull`). Building the runtime and core unit-test targets directly (`cmake --build ... --target trellis-cli trellis-server trellis-devices trellis-smoke post-replay`) succeeded cleanly.

## 3. Observed measurements on Windows 11 ARM64 (`arm64-pc-windows-msvc`)

1. **Device discovery (`trellis-devices.exe --init`):**
   - Registered backends: `1` (`CPU`)
   - Device `0`: `Snapdragon(R) X Plus - X1P42100 - Qualcomm(R) Oryon(TM) CPU`, `3284 MiB free / 15983 MiB total`
   - Executable PE machine header: `0xaa64` (`trellis-cli.exe`: `1,300,992` bytes; `trellis-server.exe`: `1,644,032` bytes; `trellis-devices.exe`: `11,776` bytes; `trellis-smoke.exe`: `59,392` bytes)
2. **GGUF weight load & tensor verification (`trellis-smoke.exe q4/ss_dec.gguf -1`):**
   - Verified SHA-256 (`2790b5eecb261cc877d9bf175ce2bd6dd48cd65be8c042c5f5bc023dfca01cf7`, `147,379,392` bytes)
   - Elapsed wall time: **`0.125 s`** (`8` CPU threads)
   - Peak RSS: **`157.8 MB`**
   - Result: `arch: trellis2-ss-dec`, `74` tensors, `0.147 GB`, `OK`
3. **Postprocess mesh -> UV-textured GLB (`post-replay.exe sample.post out.glb --no-remesh --faces 1000 --atlas 256`):**
   - Elapsed wall time: **`0.312 s`**
   - Peak RSS: **`7.6 MB`**
   - GLB output (`sculpt_backend.trellis2.inspect_exported_glb` & Rust `trellis_cpp::inspect_glb_metrics`):
     - `vertices: 24`, `faces: 12`
     - `materialChannels: ["diffuse_color", "roughness", "metallic"]`
     - `hasNormalMap: false`, `pbr: false`
     - `textures`: 2 embedded `256x256` `image/png` textures (`baseColorTexture` + `metallicRoughnessTexture`)
4. **Upstream unit-test binaries compiled & passed on ARM64 CPU:**
   - `trellis-test-mesh-io.exe`: `ALL OK (0 failures)`
   - `trellis-test-preprocess.exe`: `PASS: 6x6 RGBA cutout, 768 normalized values`
   - `trellis-test-voxel-pbr.exe`: `PASS 120 reflected/axis/bounded-neighborhood cases, trilinear oracle, empty volume`
   - `trellis-test-uv-chart-density.exe`: `PASS allocation oracle, shared chart continuity, equal/zero errors, incomplete coverage and invalid data`
5. **Cancellation & PBR contract:**
   - `trellis-cli` does not support an in-band stdin cancel message (`trellis-server` returns `409` on `DELETE /jobs/{id}` for active jobs). Sculpt's `TrellisCppRuntime` supervises `trellis-cli` via `process::run` (`CREATE_NO_WINDOW` + Win32 `JobObject` on Windows, `setsid`/`killpg` on POSIX), terminating the full process tree on user cancellation.
   - Default `trellis-cli` (`--normal-map off`, `--webp off`) writes `baseColorTexture` + `metallicRoughnessTexture` PNGs without `normalTexture`; Sculpt therefore sets `claimsPbr: false` on `backend/engines/trellis-cpp.json` and verifies exported GLBs dynamically via `inspect_glb_metrics`.
   - Full end-to-end 10-model Q4 CPU generation (`trellis-cli.exe <image.png> <out.glb>`) was **not** executed on this 16 GB Snapdragon host due to `3.2 GB` available RAM headroom vs ~`6.55 GB` Q4 model set + flow working set.

## 4. Repeatable build & verification commands (Windows ARM64)

```powershell
# 1. Unpack pinned pwilkin/trellis.cpp (7c600c6) + pwilkin/ggml (f8697b3) tarballs into %TEMP%\trellis-cpp-eval
# 2. Configure & build core runtime + unit tests (CPU backend, PNG textures)
& "$env:TEMP\trellis-cpp-eval\trellis.cpp\scripts\build-arm64.ps1" -Backend cpu -ExtraArgs '-DTRELLIS_WEBP=OFF'
cmake --build "$env:TEMP\trellis-cpp-eval\trellis.cpp\build-arm64-cpu" `
  --target trellis-cli trellis-devices trellis-smoke trellis-server post-replay `
  trellis-test-mesh-io trellis-test-preprocess trellis-test-voxel-pbr trellis-test-uv-chart-density -j 8

# 3. Verify devices and unit tests
& "$env:TEMP\trellis-cpp-eval\trellis.cpp\build-arm64-cpu\trellis-devices.exe" --init
& "$env:TEMP\trellis-cpp-eval\trellis.cpp\build-arm64-cpu\trellis-test-mesh-io.exe"
& "$env:TEMP\trellis-cpp-eval\trellis.cpp\build-arm64-cpu\trellis-test-preprocess.exe"
& "$env:TEMP\trellis-cpp-eval\trellis.cpp\build-arm64-cpu\trellis-test-voxel-pbr.exe"
& "$env:TEMP\trellis-cpp-eval\trellis.cpp\build-arm64-cpu\trellis-test-uv-chart-density.exe"
```
