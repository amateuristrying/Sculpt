# Snapdragon / Windows ARM64 Native Inference Investigation

This report records the empirical native Windows ARM64 (`aarch64-pc-windows-msvc`) inference evaluation on physical Snapdragon hardware. No x64 emulation shortcuts are used or claimed as native support.

## 1. Decision summary

- **Desktop App Shell (Windows ARM64):** Remains **Beta** — verified natively on physical Snapdragon (`PE 0xaa64`, `mode=native-arm64`, WebView2 `0xaa64`, NSIS install/launch/uninstall, hardware discovery, library persistence, Workspace Demo, and GLB/STL export).
- **Local AI Inference (Windows ARM64):** Remains **Unsupported / unverified** (`InsufficientResources` on 16 GB hosts for `trellis.cpp` CPU; `Unsupported` for `TripoSR`, `TRELLIS.2`, ARM64 Vulkan, and Qualcomm QNN/HTP). No real end-to-end local image-to-3D generation completed on the physical 16 GB Snapdragon target.

## 2. Physical target under test

| Property | Measured value |
|---|---|
| OS / Build | Microsoft Windows 11 Pro ARM64 (`10.0.26200`) |
| SoC / CPU | `Snapdragon(R) X Plus - X1P42100 - Qualcomm(R) Oryon(TM) CPU` (`8` cores / `8` logical processors) |
| Physical RAM | `15,982.7 MB` (`~16 GB` unified memory; `~2.7–3.3 GB` free during test runs) |
| GPU | `Qualcomm(R) Adreno(TM) X1-45 GPU` (Driver `31.0.178.0`, Vulkan `1.3.351` ICD `qcvk_icd_arm64x.json`, Direct3D 12 + DirectML `directml_arm64.dll`, plus Mesa Dozen `26.3.0-devel` D3D12 mapping layer) |
| NPU | `Snapdragon(R) X Plus - X1P42100 - Qualcomm(R) Hexagon(TM) NPU` (`DriverVersion 30.0.225.10000`, `qcadsprpc8380.sys` / `qcasd8380.sys` FastRPC drivers) |
| Installed SDKs | Visual Studio 2022 Build Tools (`MSVC` ARM64 + `Clang` ARM64), CMake `4.3.1`, `vulkan-1.dll` `1.4.357` runtime loader. **Absent:** LunarG Windows ARM64 `VULKAN_SDK` (`glslc.exe` / `SPIRV-Headers`), `QNN_SDK_ROOT` (`QnnHtp.dll`), `HEXAGON_SDK_ROOT` (`hexagon_sdk.json` / `Hexagon Tools`), `HEXAGON_HTP_CERT` / test-signing. |

## 3. Native ARM64 build & runtime measurements (`trellis.cpp`)

Evaluated `pwilkin/trellis.cpp` (`7c600c64b547fddb989c66df0b1cb045add788ed`) and `pwilkin/ggml` (`f8697b33795db2ee6a2569b40853ca6aaa69f9b9`) using native `arm64-pc-windows-msvc` builds (`PE 0xaa64`):

| Target / Benchmark | Build / Run Result | Elapsed Wall Time | Peak RSS | Notes |
|---|---|---|---|---|
| `scripts\build-arm64.ps1 -Backend cpu -ExtraArgs '-DTRELLIS_WEBP=OFF'` | **Built & passed** | — | — | Native `0xaa64` binaries (`trellis-cli.exe`, `trellis-devices.exe`, `trellis-smoke.exe`, `trellis-test-ss-dec.exe`, `post-replay.exe`, and C++ unit tests) |
| `scripts\build-arm64.ps1 -Backend vulkan` | **Blocked (`exit 1`)** | — | — | Fails with `Vulkan SDK not found`: `VULKAN_SDK` (`glslc.exe` + `SPIRV-Headers`) is absent on host |
| `scripts\build-arm64.ps1 -Backend hexagon` | **Blocked (`exit 1`)** | — | — | Fails with `Hexagon SDK not found`: `HEXAGON_SDK_ROOT` (`hexagon_sdk.json` + `Hexagon Tools`) is absent on host |
| `trellis-devices.exe --init` | **Passed** | `0.073 s` | `3.7 MB` | Reports `1` backend (`CPU`: `Snapdragon(R) X Plus - X1P42100`, `2738 MiB free / 15983 MiB total`) |
| `trellis-smoke.exe q4/ss_dec.gguf -1` | **Passed** | `0.352 s` | `163.5 MB` | Loads `0.147 GB` (`74` tensors) SHA-256 verified Q4 GGUF on ARM64 CPU |
| `trellis-test-ss-dec.exe ss_dec.gguf ... -1` (`ss_decode` `16³ -> 64³` Conv3D neural pass) | **Passed forward compute** | `7.382 s` | `773.8 MB` | Peak working set is `~5.3×` the `147 MB` model weight size (`IM2COL_3D` + F32 activations on 8 Oryon threads) |
| `post-replay.exe` (synthetic `.post` -> GLB) | **Passed** | `0.312 s` | `7.6 MB` | Exports `baseColorTexture` + `metallicRoughnessTexture` without normal map |
| Full 10-model `6.55 GB` Q4 `trellis-cli.exe` generation | **Blocked / gated** | — | — | Requires `10` Q4 GGUFs (`6,546,263,488` bytes) + multi-GB sparse DiT & `FlexiDualGrid` working buffers (`~830 MiB` `feats7` alone), exceeding `16 GB` (`~2.7–3.3 GB` free) headroom; gated at `32 GB+` RAM / `8 GB+` free RAM |

## 4. Candidate runtime, SDK, and operator constraints on Windows ARM64

PyPI wheel and toolchain availability were inspected directly alongside upstream `trellis.cpp` and `ggml-hexagon` sources:

1. **PyTorch / Python (`TripoSR`, `TRELLIS.2`):**
   - PyPI (`torch==2.15.0`) publishes **0 `win_arm64` wheels** (`win_amd64` only).
   - `uv` (`0.12.5`) publishes **0 `windows-aarch64` Python distributions** (`windows-x86_64` only).
   - `TRELLIS.2` additionally requires Linux/NVIDIA CUDA-only operators (`flash-attn`, `nvdiffrast`, `CuMesh`, `FlexGEMM`, `o-voxel`).
   - Running x64 Python wheels under Windows x64 emulation violates Sculpt's native ARM64 requirement and provides no GPU/NPU acceleration.

2. **DirectML (`onnxruntime-directml`):**
   - Although Windows ARM64 includes `directml.dll` and `directml_arm64.dll`, PyPI (`onnxruntime-directml==1.24.4`) publishes **0 `win_arm64` wheels** (`win_amd64` only).
   - Neither TripoSR nor TRELLIS.2 ships a validated ONNX/DirectML conversion covering custom marching cubes (`torchmcubes`), triplane sampling, sparse 3D convolutions, or `FlexiDualGrid`.

3. **Qualcomm QNN / Hexagon HTP (`ggml-hexagon`, `onnxruntime-qnn`):**
   - PyPI `onnxruntime-qnn==2.8.0` publishes `win_arm64` wheels (`cp311`–`cp314`), and Windows ARM64 includes the Hexagon NPU FastRPC driver (`qcadsprpc8380.sys`), but `QNN_SDK_ROOT` (`QnnHtp.dll`) and `HEXAGON_SDK_ROOT` are not part of the base OS.
   - Building `trellis.cpp` with `-DGGML_HEXAGON=ON` requires `HEXAGON_SDK_ROOT` (`hexagon_sdk.json` + Hexagon Tools `toolv19_v81`) and Windows driver-catalog signing (`inf2cat.exe /os:10_25H2_ARM64` + `signtool.exe` with `HEXAGON_HTP_CERT` / Windows test-signing) before Windows FastRPC loads `libggml-htp-*.so`.
   - **Operator gaps in `ggml-hexagon` (`ggml-hexagon.cpp`):** Supports attention/transformer primitives (`MUL_MAT`, `FLASH_ATTN_EXT`, `ROPE`, `NORM`, `RMS_NORM`, `SOFT_MAX`, `IM2COL`), but **lacks** `GGML_OP_CONV_3D`, `GGML_OP_IM2COL_3D` (used by `ss_decoder.cpp`), `GGML_UNARY_OP_GELU_ERF` (used by `birefnet.cpp` and `dinov3.cpp`), deformable convolution (`deform_conv`), and sparse 3D convolutions (`sparse.cpp`).
   - **Upstream HTP workarounds (`trellis_cli.cpp`):** `trellis.cpp` explicitly forces `BiRefNet` and `ss_dec` off HTP onto CPU (citing HTP nondeterminism on small BiRefNet convolutions and `CONT`/view-to-`ADD` miscomputation in `ss_dec`) and requires `ggml_backend_sched` fallback (`HTP` -> optional `Vulkan` -> `CPU`).

4. **ExecuTorch:**
   - PyPI (`executorch==1.6.0`) publishes **0 `win_arm64` wheels** (`win_amd64` only).
   - Upstream ExecuTorch Qualcomm QNN delegation targets Android `aarch64` (`QNN_SDK_ROOT` + Android NDK) ahead-of-time static graphs rather than native Windows ARM64 MSVC desktop apps, and does not cover dynamic sparse 3D coordinates, marching cubes, or `FlexiDualGrid` extraction.

## 5. Runtime enforcement in Sculpt

- `src-tauri/src/harness/hardware/windows.rs` probes `QNN/HTP` separately (`driver_available` from the Qualcomm Hexagon NPU device class vs `runtime_available` from `QnnHtp.dll` / `QNN_SDK_ROOT` / `HEXAGON_SDK_ROOT`), reports `runtime_missing` when the driver lacks SDK/runtime libraries, and keeps `QNN/HTP` out of `computeBackends` when unavailable.
- `src-tauri/src/harness/trellis_cpp.rs` enforces native PE machine architecture verification (`0xaa64` on Windows ARM64, rejecting `0x8664` x64 emulation) before execution or marking `trellis-cli.exe` as installed.
- `TripoSR` and `TRELLIS.2` remain `Unsupported` on Windows ARM64; `trellis-cpp` ARM64 Vulkan and Hexagon HTP remain `Unsupported / Unavailable`; `trellis-cpp` ARM64 CPU stays gated at `32 GB+` RAM / `8 GB+` free RAM (`InsufficientResources` on 16 GB Snapdragon devices).
