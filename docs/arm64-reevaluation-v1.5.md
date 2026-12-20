# Windows ARM64 Snapdragon Inference Re-Evaluation (`v1.5.2`)

**Evaluation date:** 2026-12-20  
**Target host:** Windows 11 ARM64 (`10.0.26200.0`), `15.6 GB` RAM (`PROCESSOR_ARCHITECTURE=ARM64`)  
**Decision:** **Remains app-only Beta (`Unsupported / unverified` for Local AI Inference).**

## Trigger inventory

| Trigger / Blocker | Observed State (2026-12-20) | Gate Status |
| --- | --- | --- |
| Native `win_arm64` Python binary | `sysconfig.get_platform()` = `win-amd64`, PE machine `0x8664` (x64-emulated `Python 3.12.10`) | Blocked |
| Native `win_arm64` `torch` accelerator wheel | Installed `torch 2.14.1+cpu` (CPU-only, `cuda: False`, emulated x64) | Blocked |
| Native `win_arm64` `onnxruntime-directml` wheel | `onnx` / `onnxruntime` missing; `probe_onnx_directml_host()` = `blocked_missing_win_arm64_wheel` | Blocked |
| Native `win_arm64` `executorch` wheel | Missing | Blocked |
| Vulkan SDK / `glslc` | `VULKAN_SDK` unset; `glslc` missing from `PATH` | Blocked |
| Qualcomm Hexagon / QNN SDK | `HEXAGON_SDK_ROOT` unset; `qnn-net-run` missing from `PATH` | Blocked |
| CUDA toolchain | `CUDA_PATH` unset; `nvcc` missing from `PATH` (expected on Snapdragon) | N/A |
| `32 GB+` RAM `trellis.cpp` CPU headroom | Host has `15.6 GB` RAM (`< 32 GB`) | Blocked |

## Policy

Sculpt does not count x64-emulated CPU execution as native ARM64 inference support. Re-evaluation should resume only after at least one upstream native trigger lands (native `win_arm64` PyTorch/ORT-DirectML/ExecuTorch wheel, `ggml-hexagon` 3D operators, or a physical `32 GB+` ARM64 machine running `trellis.cpp` end-to-end through export).
