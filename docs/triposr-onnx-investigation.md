# Sculpt-Owned TripoSR ONNX Runtime Investigation (`v1.3.5`)

**Status:** **HOLD / BLOCKED on Windows ARM64**; **Pending physical target hardware on Windows x64 DirectML**

## 1. Export Contract & Provenance Policy

Third-party community TripoSR ONNX re-exports (`brodatech/triposr-onnx`, `heliosoph/triposr-onnx`) are **rejected** by `backend/sculpt_backend/triposr_onnx.py` due to conflicting licence metadata (MIT card vs Stability Community License text) and unpinned provenance.

Any future ONNX experiment must use Sculpt's own pinned export from MIT `stabilityai/TripoSR` (`5b521936`):
- **Opset:** 17 (two graphs: `image_to_triplane` + `nerf_mlp_sampler`)
- **Surface extraction:** host-side marching cubes (no custom CUDA extension)
- **Material honesty:** `vertex_color` only (`claimsPbr: false`)
- **Execution-provider rule:** `select_execution_provider` refuses silent fallback from `DmlExecutionProvider` to `CPUExecutionProvider`; CPU execution requires explicit `allow_cpu_fallback=True`.
- Sparse-decoder batching concepts noted from Modelado (Apache-2.0); no third-party C# code vendored.

## 2. Live Host Probe (Windows 11 ARM64, Snapdragon X Plus 16 GB)

Recorded via `python -m sculpt_backend.triposr_onnx` / `probe_onnx_directml_host()` on `2026-12-19`:

| Field | Observed value |
|---|---|
| Platform / host machine | `win32` / `ARM64` |
| Python | `3.12.10` (`64 bit (AMD64)` — **x64 emulated on ARM64**) |
| `onnx` installed | `false` (`ModuleNotFoundError`) |
| `onnxruntime` installed | `false` (`ModuleNotFoundError`) |
| `torch` installed | `2.14.1+cpu` (x64 emulated, CPU-only) |
| Native `win_arm64` `onnxruntime-directml` wheel | `false` (0 upstream wheels verified) |
| Probe status | **`blocked_missing_win_arm64_wheel`** |

## 3. Next Gate

- **Windows ARM64:** Re-evaluate only if upstream publishes native `win_arm64` `onnxruntime-directml` (or WebGPU/QNN) wheels.
- **Windows x64 DirectML:** Build the two-graph ONNX export from pinned MIT `stabilityai/TripoSR` on a physical Windows x64 machine with DirectML GPU, run the frozen `sculpt-cross-engine-protocol-v1` benchmark, and verify explicit (never silent) fallback handling.
