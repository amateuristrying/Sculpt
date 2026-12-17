# Sculpt

A local-first desktop application for an image-to-3D asset pipeline: **Generate → Refine → Texture → Export**.

**Your hardware. Your files. Your inference.** Tauri 2 and Rust own the desktop application; React, TypeScript, and React Three Fiber provide the workspace. No Electron, cloud inference, accounts, or generation API is used.

## Platform and package matrix

Sculpt explicitly separates **Desktop App Shell** validation (installer, native launch, hardware detection, image import, local library persistence, Workspace Demo, and GLB/OBJ/STL export) from **Local AI Inference** validation:

| Platform / arch | Package format | Desktop App Shell | Local AI Inference |
|---|---|---|---|
| Windows x64 (`x86_64-pc-windows-msvc`) | NSIS per-user EXE (`*_windows-x64-setup.exe`) | Verified under x64 emulation (clean install, upgrade/re-install, launch, and uninstall tested; native x64 hardware/CI run pending) | **Experimental / unverified** (TripoSR CUDA opt-in experimental; physical Windows x64 + NVIDIA GPU inference pending; TripoSR CPU unsupported) |
| Windows ARM64 (`aarch64-pc-windows-msvc`) | Conditional NSIS per-user EXE (`*_windows-arm64-setup.exe`) — **Beta** | Verified natively on physical Snapdragon Windows 11 ARM64 (`mode=native-arm64`) | **Unsupported / unverified** (app-only Beta; see [Snapdragon ARM64 investigation](docs/snapdragon-arm64.md)) |
| Ubuntu 22.04 LTS x64 (`x86_64-unknown-linux-gnu`) | `.deb` only (`*_ubuntu-22.04-x64.deb`) — **Beta** | **Pending** clean Ubuntu 22.04 runner/VM `.deb` build, install, and launch | **Experimental / unverified** on CUDA; **Unsupported** on CPU-only |
| macOS Apple Silicon (`aarch64-apple-darwin`) | `.app` / `.dmg` (`*_macos-arm64.dmg`) — **Beta** | **Beta** (ad-hoc signed; clean Mac `.dmg` retest and notarization pending) | **Beta** (Apple Silicon 16 GB+ Metal/MPS TripoSR prototype baseline) |

Deferred / unsupported packages: Windows MSI, system-wide installer, Store/MSIX, and portable ZIP; Linux AppImage, RPM, Snap, Flatpak, Arch, and non-Ubuntu distributions; macOS Intel (`x86_64`), Universal, `.pkg`, and `.zip`. WSL2 Ubuntu is a developer environment only with no standalone desktop package (see [WSL2 Ubuntu developer guide](docs/wsl2-ubuntu.md)).

## Run on Windows (desktop shell, x64 & ARM64)

Install Node.js 22+, a current stable Rust toolchain (`x86_64-pc-windows-msvc` and/or `aarch64-pc-windows-msvc`), and Visual Studio 2022 Build Tools (Desktop development with C++). From the project directory:

```powershell
npm install
npm test
cargo test --manifest-path src-tauri/Cargo.toml --target aarch64-pc-windows-msvc
npm run desktop:build -- --target aarch64-pc-windows-msvc --bundles nsis
npm run desktop:verify:windows-arm64
```

Replace `aarch64-pc-windows-msvc` / `windows-arm64` with `x86_64-pc-windows-msvc` / `windows-x64` when targeting Windows x64. This produces a per-user NSIS installer (`Sculpt_<version>_arm64-setup.exe` or `Sculpt_<version>_x64-setup.exe`) and stores local library and shell log data under `%LOCALAPPDATA%\com.sculpt.desktop\` (`library\`, `library-development\`, `logs\`). On Windows, local AI reconstruction (TripoSR) remains **Experimental / unverified** (Windows x64 + NVIDIA CUDA 12.6 opt-in experimental pending physical NVIDIA GPU validation; Windows ARM64 and TripoSR CPU unsupported); the desktop shells run native host execution, hardware detection, native image import, local library persistence, the Workspace Demo, and GLB/OBJ/STL export. See [Windows desktop shell notes (x64 & ARM64)](docs/windows-shell.md).

## Run on Ubuntu 22.04 LTS x64 (desktop shell, `.deb`)

Ubuntu 22.04 LTS x64 (`.deb` only) is the sole initial Linux target; AppImage, RPM, Snap, Flatpak, and other Linux distributions are not supported. Install Node.js 22+, a current stable Rust toolchain (`x86_64-unknown-linux-gnu`), and Tauri's WebKitGTK 4.1 system prerequisites (`libwebkit2gtk-4.1-dev`, `build-essential`, `curl`, `wget`, `file`, `libxdo-dev`, `libssl-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `patchelf`). From the project directory on Ubuntu 22.04:

```sh
npm ci
npm test
npm run desktop:build -- --target x86_64-unknown-linux-gnu --bundles deb
npm run desktop:verify:linux-x64
```

This produces `Sculpt_<version>_amd64.deb` under `src-tauri/target/x86_64-unknown-linux-gnu/release/bundle/deb/` and stores local library and shell log data under `~/.local/share/com.sculpt.desktop/` (`library/`, `library-development/`, `logs/`). Clean Ubuntu 22.04 install, shared-library resolution, desktop launch, and uninstall can be verified on an Ubuntu 22.04 x64 host with `bash scripts/verify-ubuntu-deb-install.sh`. On Linux, local AI reconstruction (TripoSR `linux-x64-cuda` via `backend/requirements.linux-cuda.lock`) remains **Experimental / unverified** on NVIDIA CUDA (`Unsupported` on CPU-only or ARM64 hosts); clean Ubuntu 22.04 x64 VM/CI `.deb` build, install, launch, and physical NVIDIA GPU inference verification remain pending an Ubuntu 22.04 x64 host/runner. See [Ubuntu 22.04 desktop shell notes](docs/linux-shell.md).

## Run on macOS

Install Node.js 22+, a current stable Rust toolchain, and Xcode Command Line Tools (`xcode-select --install`). Then, from the project directory:

```sh
npm install
npm run desktop
```

The initial Cargo build downloads and compiles native dependencies. Later launches are faster. `npm run desktop` starts both the local UI development server and the native Tauri application. The target development profile is an Apple M4 MacBook Air with 16 GB unified memory and 256 GB storage.

```sh
npm test                 # Geometry and harness tests
npm run build            # Type-check and build the UI
cargo test --manifest-path src-tauri/Cargo.toml
npm run desktop:build    # Build the macOS .app and .dmg
```

Native bundles appear under `src-tauri/target/aarch64-apple-darwin/release/bundle/` (or `src-tauri/target/release/bundle/` when no `--target` is passed). Local builds use ad-hoc signing. Developer ID signing and notarization remain release work. Only Apple Silicon (`aarch64-apple-darwin`) `.app` and `.dmg` bundles are configured (`src-tauri/tauri.macos.conf.json`); Intel Mac, Universal, `.pkg`, and `.zip` packages are deferred. `npm run dev` is available for UI development at `http://127.0.0.1:1420`, using a clearly labelled M4 hardware fixture. It does not detect the browser host's actual hardware.

See [Mac preview installation and first generation](docs/mac-preview.md) for the usable desktop workflow and current release limits. `npm run desktop:verify:macos-arm64` checks the built `.app` and `.dmg` architecture (`arm64` only), local signature, version, and bundled Python/installer/license files. Successful public CI runs also provide a `Sculpt-macOS-arm64-preview` download containing the Apple Silicon `.dmg` (`Sculpt_<version>_aarch64.dmg`) and `SHA256SUMS.txt`; model weights are installed separately on first use.

## What works

- Native hardware inspection and a machine-specific engine planning catalog.
- Native PNG, JPG, and WEBP import into a Rust-owned source registry with size/type/dimension checks and SHA-256 identity.
- Local TripoSR reconstruction on Apple Silicon/Metal through an isolated Python worker, with cancellable progress, GLB validation, vertex colors, and real asset loading in the viewport.
- In-app runtime installation, cancellation, repair, checksum verification, and disposable package-cache clearing.
- Foreground preview and add/erase brush correction before reconstruction, with immutable source-bound masks and restoration from the library. Mask preparation runs independently of reconstruction. See [mask workflow and current evaluation limits](docs/foreground-masks.md).
- Memory estimates and headroom checks before loading the model, plus automatic background removal or explicit background preservation.
- Orbit, pan, zoom, camera reset, grid, lighting, material color, and material/wireframe/points/technical views.
- Draft, balanced, and high geometry detail, an asset processing stack, and live geometry metadata.
- Real cached-scene refinement: extraction resolution 96–256, surface density, small-fragment removal, and Taubin smoothing. Each refinement saves a separate version and reuses the original image inference.
- Persistent local library (schema v3) with version lineage navigation, source/mask/manifest/mesh/cache SHA-256 integrity verification, interrupted-job recovery, reopening after relaunch, direct GLB/OBJ/STL export from the library, and verified folder backups. See [library, recovery, and backup guide](docs/library-and-backup.md).
- Free local generation, refinement, and export in both development and packaged builds, with no activation or generation quota. Sculpt code is [MIT licensed](LICENSE); model weights and dependencies retain their own licenses (see [third-party notices](THIRD_PARTY_NOTICES.md) and [security and licensing notes](docs/security-and-licensing.md)).
- Privacy-safe, user-initiated [diagnostics and support](docs/diagnostics-and-support.md): previewable, redactable `.zip` diagnostic bundle excluding source images, masks, prompts, 3D geometry, and secrets by default, with a manual GitHub Issues link and zero telemetry.
- Binary glTF (`.glb`) export through the native save dialog (Windows, Ubuntu, and macOS). Reconstructed assets contain geometry, normals, linear vertex colors, and an explicit nonmetallic material. Refine can optionally pack UVs with MIT xatlas, reduce faces with MIT fast-simplification, and embed a 1K or 2K color texture in the GLB. Viewport grids, lights, and technical overlays are excluded.
- Native Wavefront OBJ + MTL + PNG texture sidecar export (`save_generated_obj`) with relative sidecar paths, GLB material channel splitting (`roughness` / `metallic` / `normal` / `baseColor`), UV orientation alignment (`1 - v`), and sRGB `v x y z r g b` support for vertex-color-only assets.
- Native binary STL export for saved desktop assets, with explicit height/unit selection (`mm`, `cm`, `in`, written in millimetres), asset-aware up-axis handling (`Auto`, `Y-up → Z-up`, `Keep Z-up`), XY bed centering, `Z = 0` base placement, and explicit geometry-only / unverified slicer warnings.
- See [export format and validation notes](docs/export-formats.md) and [STL export notes](docs/stl-export.md).
- See [system requirements, release-candidate matrix, and known issues](docs/system-requirements-and-known-issues.md), [release notes (`1.0.3`)](docs/release-notes.md), and [evaluation corpus and cross-engine benchmarks](docs/evaluation-and-benchmarks.md).

## Install, uninstall, privacy, and support

- **Install & uninstall:**
  - **Windows (x64 & ARM64 Beta):** Run the per-user NSIS installer (`Sculpt_<version>_windows-x64-setup.exe` or `Sculpt_<version>_windows-arm64-setup.exe`, installs under `%LOCALAPPDATA%\Sculpt` with no administrator elevation required). Uninstall via Windows **Settings → Apps** or `uninstall.exe`.
  - **Ubuntu 22.04 LTS x64 (Beta):** Install via `sudo apt-get update && sudo apt-get install -y ./Sculpt_<version>_ubuntu-22.04-x64.deb`; remove via `sudo apt-get remove -y sculpt`.
  - **macOS Apple Silicon (Beta):** Open `Sculpt_<version>_macos-arm64.dmg` and drag `Sculpt.app` to Applications (builds currently use ad-hoc signing; see [Mac preview instructions](docs/mac-preview.md)); move `Sculpt.app` to Trash to uninstall.
  - **User data preservation:** Uninstalling or upgrading Sculpt removes only application binaries and never deletes your local asset library (`library/`) or logs.
- **Local processing & privacy promise:** Source images, foreground masks, prompts, generated meshes, refinements, and library manifests stay on your device. There are no accounts, credits, cloud inference, cloud LLMs, telemetry, analytics, or automatic crash uploads. Network activity is restricted to visible, user-initiated downloads of pinned upstream runtimes and model weights (verify checksums via `SHA256SUMS.txt` and `npm run sbom:generate`).
- **Support:** Report bugs or feature requests on [GitHub Issues](https://github.com/amateuristrying/Sculpt/issues/new). Use **Diagnostics & support** inside Sculpt to preview, customize redactions, and export a privacy-safe `.zip` bundle for manual attachment.

## Local runtime setup

Open Sculpt and choose **Install local engine** on the hardware setup screen. The installer prepares an isolated Python 3.11 environment (`uv`), the pinned TripoSR engine, PyTorch dependencies, and the reconstruction/background-removal models. A bundled app does not require a separately installed Python, Git, or uv. Allow 5 GB free space and an internet connection for initial setup. Baseline TripoSR targets **Apple Silicon Macs (16 GB+ memory, Metal/MPS Beta)** and **opt-in Experimental CUDA 12.6 on Windows x64 / Ubuntu 22.04 x64** (`6 GB+` VRAM NVIDIA GPU, `16 GB+` RAM); Windows ARM64 remains an app-only Beta shell without local AI inference. Optional engines (`trellis-2`, `trellis-cpp`) remain uninstalled unless explicitly selected and opt-in from the engine catalogue.

After opening the native workspace once, subsequent launches skip setup when the remembered reconstruction engine is still compatible and the runtime is ready. A missing or damaged runtime returns to setup. The browser preview and procedural demo do not bypass setup. Hardware settings remain available from the workspace; saved assets can still be opened and exported when the model runtime needs repair.

Progress represents installation stages, not byte-accurate download percentages. Cancel stops the installer and its child processes. Hub model downloads retry transient connection failures, timeouts, HTTP 429 and server errors up to twice, retaining partial downloads and pinned revisions. Other errors still stop setup. Manual Retry also reuses cached downloads; **Verify / repair** checks model hashes and repairs damaged downloads. **Clear downloads** removes disposable package caches while preserving the installed runtime and offline model/config files.

Runtime storage:

- Development (`npm run desktop`): `.sculpt-runtime/` inside the checkout.
- Packaged app:
  - Windows: `%LOCALAPPDATA%\com.sculpt.desktop\runtime\`
  - Ubuntu / Linux: `${XDG_DATA_HOME:-~/.local/share}/com.sculpt.desktop/runtime/`
  - macOS: `~/Library/Application Support/com.sculpt.desktop/runtime/`
- `SCULPT_RUNTIME_DIR` can explicitly override the runtime location for development/testing.
- Sources and jobs live in `~/Library/Application Support/com.sculpt.desktop/library-development/` for development or `library/` for packaged builds (on Windows `%LOCALAPPDATA%\com.sculpt.desktop\`, on Linux `~/.local/share/com.sculpt.desktop/`). Each contains a versioned `library.json` (schema v3), `sources/`, `masks/`, and `jobs/` folders. Development and packaged builds use separate libraries. Version 1 and version 2 libraries migrate automatically to version 3 (saving `library.v1.bak.json` / `library.v2.bak.json` pre-migration backups), preserving sources, assets, and refinement history, backfilling missing per-asset `manifest.json` files, and stripping obsolete activation/trial records. Older Sculpt builds cannot read version 3 libraries; back up the library from **Local library → Back up library** before downgrading. See [library, recovery, and backup guide](docs/library-and-backup.md).
- Older outputs created before the persistent library remain on disk but are not automatically indexed. Assets without a scene cache need a new generation before Refine is available.

The developer CLI remains available when Python 3 and uv are already installed:

```sh
npm run backend:setup
```

Generation runs offline after setup. Both Rust and Python validate the runtime manifest, pinned revisions, dependency lockfile identity, and recorded file sizes/modification times before accepting a job. Full model checksums run at install/repair. The desktop Metal adapter reports an error if Metal is unavailable; it does not silently switch to CPU or the procedural demo. Browser/Vite previews expose only the explicit Workspace Demo.

The 16 GB profile recommends Balanced geometry. High uses a denser extraction grid and is best on 24 GB or larger Macs; it does not use a more capable AI model. Working-memory estimates are conservative guidance rather than measured total GPU memory. Jobs also check remaining memory headroom before loading weights.

After generation, **Refine geometry** reuses the saved scene to change extraction and cleanup settings. It loads only the surface decoder and keeps each version separately. [Refinement behavior and measured batch optimization](docs/refinement.md) document the controls, limits, and reproducible M4 results. Generation presets remain 96/128/192; Refine can reach 256.

## Verification and benchmarks

See [benchmark procedure and findings](backend/benchmarks/README.md). Unit suites cover the frontend, Python worker, and Rust harness, including migration from exhausted trial libraries. Playwright uses an explicit IPC test double and a self-contained GLB fixture for repeated generation, refinement, reopening, and export; an optional test also exercises real generated benchmark meshes. Native process execution and Metal inference are verified separately with opt-in Rust integration tests.

The [real-photo evaluation](backend/evaluation/README.md) uses 34 independently sourced CC0 photographs, with source URLs, license evidence, and exact hashes. `npm run backend:eval -- compare` produces an offline side-by-side HTML report with four views per mesh, timing/memory measurements, and silhouette IoU against a frozen automatic foreground mask. The camera is estimated once from the baseline; this is a regression diagnostic, not a human-ground-truth or complete 3D quality score. Photos and generated artifacts are kept out of Git.

The [mask evaluation](docs/foreground-masks.md) compares U2Net and an optional, separately downloaded MIT BiRefNet model on all 34 photos. U2Net remains the default: observed median CPU worker times were 1.20 s versus 19.35 s, with mixed selections and no independent accuracy ground truth yet. A real corrected-mask reconstruction isolates the wooden-horse test subject; it does not establish a general reconstruction-quality improvement.

CI runs `.github/workflows/ci.yml` with read-only `contents: read` permissions and offline model-hub environment guards (`HF_HUB_OFFLINE=1`, `TRANSFORMERS_OFFLINE=1`), without model weights, GPU inference, or automatic release/deploy steps. The workflow checks repository privacy/ignore hygiene (`npm run ci:hygiene`) alongside cross-platform jobs for Windows x64 (`windows-latest`), Windows ARM64 Beta (`windows-11-arm`), Ubuntu 22.04 x64 Beta (`ubuntu-22.04`, `.deb` only), and macOS ARM64 Beta (`macos-15`): each platform lane runs frontend tests/type-check build, Rust `fmt`/`clippy`/`check`/`test --locked`, Python syntax/protocol checks (full locked CPU unit tests on macOS), Playwright UI tests (on `windows-x64`, `ubuntu-x64`, and `macos-arm64`), bundle verification, and artifact hygiene checks with `SHA256SUMS.txt`. Candidate artifacts (`Sculpt-Windows-x64-shell`, `Sculpt-Windows-arm64-shell`, `Sculpt-Ubuntu-22.04-x64-shell`, `Sculpt-macOS-arm64-preview`) are retained for 14 days for human review only. Public repositories run on push/PR; private repositories require manually starting the workflow (`workflow_dispatch`).

```sh
npm run ci:hygiene
npm run backend:test
npm run test:ui                       # Workspace/lifecycle tests; requires Google Chrome
SCULPT_BENCHMARK_OUTPUT=backend/outputs/YOUR_RUN npm run test:ui
cargo fmt --manifest-path src-tauri/Cargo.toml --check
SCULPT_TEST_IMAGE=/absolute/path/to/object.jpg cargo test --manifest-path src-tauri/Cargo.toml real_image_runs_through_rust_supervisor -- --ignored --nocapture
```

## Deliberate prototype limits

TripoSR is a single-image, single-object reconstruction model. It infers unseen surfaces, so clear images with one isolated object produce the most useful results. It does not understand a full scene, guarantee semantic identity, or produce production-ready topology. The current adapter writes geometry and vertex colors; optional texture baking and face reduction are available during cached Refine. Native GLB, OBJ+MTL+textures, and STL exports are available for saved assets; PLY/3MF, quad retopology, and production-grade repair remain planned stages. The Workspace Demo is still available, but it is explicitly labelled and never presented as an AI result.

TRELLIS.2 (`trellis-2`) is registered as an opt-in **Experimental / unverified** Linux x64 + 24 GB+ VRAM NVIDIA CUDA adapter (`backend/engines/trellis2.json`); live GPU inference on physical Linux/NVIDIA hardware remains pending. Community `trellis.cpp` (`trellis-cpp`, `pwilkin/trellis.cpp`) is registered separately as an opt-in **Experimental / unverified** C++/GGML adapter using Q4 GGUF weights (distinct from Microsoft's official Python runtime; see [trellis.cpp evaluation report](docs/trellis-cpp-evaluation.md)), with untested ARM64 GPU/NPU and generic CPU backends remaining unavailable. SF3D, MLX, ONNX, WebGPU, and other native alternatives remain replaceable future slots and are not implemented. The persistent library fails closed on damaged or unsupported future snapshots without resetting user data, migrates v1/v2 libraries with pre-migration backups (`library.v*.bak.json`), and surfaces damaged records truthfully via **Verify integrity** without deleting files.

## Inference boundary

```text
React workspace
    ↓ SculptHarness interface
Tauri commands / SculptInferenceHarness (Rust)
    ↓ InferenceRuntime adapter
PythonRuntime → TripoSR (PyTorch / Metal); MockRuntime → explicit demo
    ↓ engine + user's hardware
```

- `src/harness/types.ts` is the frontend contract: hardware and engine profiles, runtime/model states, generation requests, progress, cancellation, and asset results.
- `src/harness/index.ts` routes native calls through Tauri and supplies the browser-only design preview.
- `src-tauri/src/harness/hardware/` inspects Windows (`windows.rs`: registry/WMI/CUDA/DirectML/WinML/Vulkan/QNN probes), Linux (`linux.rs`: `/proc`/`nvidia-smi`/`drm`/Vulkan), and macOS (`macos.rs`: `system_profiler`/`sysctl`/`sw_vers`/`diskutil`). Missing fields remain unknown, and detected GPU APIs never imply an installed or validated ML runtime.
- `src-tauri/src/harness/engines.rs` validates checked-in engine descriptors and plans compatible adapters/devices; `catalog.rs` presents those recommendations. See [adapter boundaries](docs/engine-architecture.md).
- `src-tauri/src/harness/mod.rs` owns job lifetime, compatibility, events, cancellation, and runtime selection. `library.rs` commits asset history atomically and migrates libraries from the old trial schema. There is no paid entitlement check.
- `src-tauri/src/harness/python.rs` supervises one isolated Python worker per job, enforces a timeout, validates protocol messages and GLB output, and records metrics. `runtime.rs` remains the replaceable adapter contract.
- `setup.rs`, `process.rs`, `paths.rs`, and `cache.rs` share native process supervision, packaged resource resolution, installation, and cache ownership. Installation and inference share a single active-operation lock.
- `backend/runtime-spec.json` pins source/model revisions, model checksums, and quality profiles. `backend/requirements.lock` pins dependency versions and package hashes. Runtime processes remain replaceable behind the harness.
- `src-tauri/src/harness/assets.rs` validates image inputs and keeps worker paths out of the UI. `src/geometry/importedAsset.ts` parses and fits returned GLBs without changing their export bytes.
- `src/geometry/sculpture.ts` owns the explicit demo geometry, metadata, and demo GLB export.

The cached-scene texture baker is implemented; see [measured results and limits](docs/texture-baking.md). Native exports are covered by [export format and validation notes](docs/export-formats.md) and [STL export notes](docs/stl-export.md). Next priorities are CUDA support and evaluation of a stronger second engine. PLY/3MF, library thumbnails and quarantine of damaged records remain planned. Output changes will be compared on the existing real-photo evaluation set; further TripoSR preset tuning is not the focus. Cached refinement is functional, but 256-resolution extraction remains substantially slower than 128 and smoothing can remove small details. Reconstruction quality still has substantial limits: noisy surfaces, uneven thin structures, and unreliable occluded/cluttered inputs. Competitive quality and cost parity with commercial generators have not been established. Application assets and studio lighting are local; no Sculpt GPU server or per-generation cloud request is used.
