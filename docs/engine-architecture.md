# Engine planning and adapter boundaries

Sculpt currently ships one neural reconstruction adapter: TripoSR through an
isolated Python worker. Its validated desktop target is Apple Silicon, Metal,
and at least 16 GB of physical memory. This is an admission floor, not a promise
that every scene fits in memory; the worker checks available memory separately.

`backend/engines/triposr.json` is a checked-in descriptor. It identifies the
engine, pinned source revision, trusted runtime specification, compiled adapter,
and hardware targets. `src-tauri/src/harness/engines.rs` validates that descriptor
and provides two boundaries:

- `plan(hardware, manifests)` is a pure compatibility function. It never installs
  anything, launches a process, or silently substitutes CPU execution.
- `resolve(engine_id, hardware)` returns a compiled `RuntimeAdapter` and an
  explicit compute device. Native generation should use fresh hardware detection
  here, independent of the profile the interface used to display recommendations.

The Windows x64 CUDA target (`windows-x64-cuda`, backed by
`backend/requirements.windows-cuda.lock` and x64 Python 3.11 `win-amd64`) and
Ubuntu 22.04 x64 CUDA target (`linux-x64-cuda`, backed by
`backend/requirements.linux-cuda.lock` and x86_64 ELF Python 3.11 `linux-x86_64`)
are registered as opt-in **Experimental** candidates: when requested explicitly,
runtime setup and worker execution target `"cuda"` only after host architecture
and CUDA availability checks pass, without silently downgrading to CPU. The
remaining CUDA and CPU targets remain unvalidated and unavailable. Their
presence documents evaluation candidates; it does not claim NVIDIA, Windows,
Linux, or Intel Mac support. Runtime installation and health checks remain
separate from hardware compatibility. A compatible machine may still need to
install or repair its runtime.

Descriptors cannot contain shell commands or arbitrary worker entry points.
Adapters are a Rust enum reviewed and compiled with the application, and runtime
specification paths are allowlisted. No remotely downloaded descriptor can add
executable behavior. A future update mechanism would need a separate trust and
signing design.

The `licenseIdentifier` field records component metadata. TripoSR's local source
includes an MIT license. This field is not a review of every weight, dependency,
or prospective replacement engine. Additions require their own provenance and
license review; the registry does not declare any other model suitable for
commercial distribution.

## Adding an engine

1. Add a compiled adapter with explicit worker protocol, cancellation, output
   validation, and tests. Engine-specific imports and extraction belong inside
   that adapter rather than in the UI.
2. Add a descriptor and pinned runtime specification. Keep target validation
   false until hardware execution and installation have been exercised.
3. Add compatibility fixtures, installation/repair checks, and reconstruction
   benchmarks on the supported hardware. Only then enable the target.
4. Connect the adapter in the native runtime factory. Keep source identity,
   durable jobs, asset validation, and progress shared in the harness.

This registry is an incremental boundary, not a completed multi-engine runtime
system. The bundled catalogue exposes implemented adapters (`triposr`, `trellis-2`,
`trellis-cpp`, and `demo`, with no unimplemented placeholder entries) and wires descriptor metadata—
supported input modes, material/PBR channels, resource thresholds, licence,
pinned revision, upstream URL, declared target backends, known limits, and live
installation state (`installed`, `not_installed`, `repair_required`,
`not_required`, `unavailable`)—into both the Setup chooser and the Workspace
environment dialog. Prompt inputs are rendered only when the selected engine's
descriptor declares `text_prompt` and a prompt-consuming workflow in
`promptCapabilities.workflows` (`image_prompt`, `text_only`, or explicitly
experimental `multi_stage` text-to-image-to-3D), and full PBR is labelled only
when `claimsPbr` and required channels (`diffuse_color`/`vertex_color`,
`normal`, `roughness`, `metallic`) are present. All four currently bundled
adapters (`triposr`, `trellis-2`, `trellis-cpp`, and `demo`) explicitly declare
`image_only` and reject prompt payloads across Rust request validation and
worker entry points; when a prompt-capable adapter is registered, local
deterministic templates preserve both `originalPrompt` and `composedPrompt` in
`library.json` with zero cloud prompt processing.

The current Python installer and health checker still implement the
TripoSR layout with profile-selected dependency locks (`requirements.lock` on
macOS Apple Silicon, `requirements.windows-cuda.lock` for opt-in Windows x64
CUDA, and `requirements.linux-cuda.lock` for opt-in Ubuntu x64 CUDA). Per-engine
environment directories and full multi-backend process supervision remain incremental
work. The procedural demo remains registered solely for the existing workspace
preview and is explicitly not reconstruction.

## Official TRELLIS.2 Linux/NVIDIA experiment (`trellis-2`)

`backend/engines/trellis2.json` and `backend/trellis2-runtime-spec.json` register
Microsoft `TRELLIS.2` (`75fbf0183001ed9876c8dbb35de6b68552ee08bd`) and its
`microsoft/TRELLIS.2-4B` checkpoints (`af44b45f2e35a493886929c6d786e563ec68364d`,
plus `microsoft/TRELLIS-image-large` sparse structure decoder
`25e0d31ffbebe4b5a97464dd851910efc3002d96`) as an **opt-in Experimental**
adapter (`RuntimeAdapter::Trellis2` → `backend/trellis2_worker.py` →
`backend/sculpt_backend/trellis2.py`):

- **Platform & hardware gates:** Targets **Linux `x86_64` + NVIDIA CUDA** only,
  enforcing a `24 GB+` dedicated VRAM floor, `32 GB+` RAM floor (`64 GB`
  recommended, `12 GB` available RAM headroom), and `~30 GB` installed footprint
  (`~16.4 GB` weight download). CPU execution, Windows, macOS, and ARM64 are
  marked `Unsupported` with zero silent downgrade.
- **CUDA operators & licence boundaries:** Pin definitions live in
  `backend/requirements.trellis2-linux-cuda.txt` (`torch==2.6.0+cu124`,
  `flash-attn==2.7.3`, `nvdiffrast@v0.4.0`, `nvdiffrec`, `CuMesh`, `FlexGEMM`,
  and `o-voxel`). While TRELLIS.2 source and 4B weights are MIT-licensed,
  `nvdiffrast` carries the non-commercial NVIDIA Source Code License, image
  conditioning uses Meta DINOv3 (`facebook/dinov3-vitl16-pretrain-lvd1689m`),
  and upstream automatic background removal uses `briaai/RMBG-2.0` (`CC-BY-NC 4.0`,
  bypassed when Sculpt supplies a foreground mask).
- **Truthful material reporting & validation status:** `o_voxel.postprocess.to_glb`
  outputs `baseColorTexture` (`diffuse_color`), `metallicRoughnessTexture`
  (`roughness`, `metallic`), and vertex normals without a separate tangent-space
  normal map; `trellis2.json` therefore declares `claimsPbr: false` and the
  worker inspects exported GLBs directly. Because no physical Linux x64 24 GB+
  NVIDIA GPU is present on the development host, live TRELLIS.2 CUDA inference,
  operator compilation, memory profiling, and exported GLB verification on real
  hardware remain **Experimental / unverified**.

## Community `trellis.cpp` C++/GGML adapter (`trellis-cpp`)

`backend/engines/trellis-cpp.json` and `backend/trellis-cpp-runtime-spec.json`
register Piotr Wilkin's community C++/GGML implementation
(`pwilkin/trellis.cpp` commit `7c600c64b547fddb989c66df0b1cb045add788ed`,
`pwilkin/ggml` submodule `f8697b33795db2ee6a2569b40853ca6aaa69f9b9`, MIT) as a
distinct opt-in **Experimental** native adapter (`RuntimeAdapter::TrellisCpp` →
`src-tauri/src/harness/trellis_cpp.rs`), separate from Microsoft's official
Python `TRELLIS.2` runtime:

- **Native process supervision without Python:** `TrellisCppRuntime` invokes the
  native `trellis-cli` executable directly under `process::run` (Win32
  `JobObject` / POSIX `killpg` cancellation), staging pre-matted RGBA PNGs when
  Sculpt masks or `BackgroundMode::Keep` are active, passing `--require-gpu`
  for non-CPU targets, and inspecting exported GLBs with `inspect_glb_metrics`.
- **Opt-in Q4 GGUF weights & install state:** Pins all 10 Q4 `.gguf` files
  (`~6.55 GB`, SHA-256 verified) from `ilintar/trellis2-gguf`
  (`a57397bd3d351599d9729fc144b3f87c3f87d65b`). `catalog.rs` marks `trellis-cpp`
  as `installed` only when both the pinned GGUF weights and native `trellis-cli`
  binary are present.
- **Material truth & untested backend gates:** Default `trellis-cli` omits a
  tangent-space normal map (`claimsPbr: false`). Windows ARM64 Vulkan, Qualcomm
  Hexagon HTP, and generic CPU paths remain `Unsupported / Unavailable`;
  Windows ARM64 CPU compiles natively (`arm64-pc-windows-msvc`) and is gated at
  `32 GB+` RAM / `8 GB+` free RAM + explicit CPU confirmation; x64 CUDA/Vulkan
  and macOS Metal remain `Experimental / unverified`. See
  [trellis.cpp evaluation report](trellis-cpp-evaluation.md).

## Unpromoted spike & licence-blocked engines (`v1.3`)

Experimental spike descriptors live outside `backend/engines/` (under `backend/engines/spikes/`) so they never enter the live desktop catalogue before passing the frozen promotion protocol ([engine-promotion-v1.3.md](engine-promotion-v1.3.md)):

- **`triposg` (Experimental spike — hold):** MIT code/weights targeting 8–12 GB NVIDIA CUDA (`backend/triposg_worker.py`, per-engine venv `engines/triposg/venv`). Hard-bypasses `briaai/RMBG-1.4` by requiring Sculpt pre-masked RGBA inputs; outputs shape-only (`claimsPbr: false`). Pending physical 8–12 GB CUDA benchmark.
- **`pixal3d` (Gated spike — blocked):** MIT cards, TRELLIS.2 O-Voxel backbone (`claimsPbr: false`). Adoption blocked pending auxiliary-licence audit (`DINOv3` mirror, `MoGe-2`, `rembg`, `nvdiffrast` NC, unpinned `utils3d`) and single-image subset hashing (full 46 GB HF repo mirror refused). See [pixal3d-licence-audit.md](pixal3d-licence-audit.md).
- **TripoSR ONNX / DirectML (Hold):** Sculpt-owned export contract from MIT `stabilityai/TripoSR` (`5b521936`); rejects conflicting community re-exports and silent CPU fallback. Windows ARM64 blocked on missing upstream `win_arm64` `onnxruntime-directml` wheels. See [triposr-onnx-investigation.md](triposr-onnx-investigation.md).
- **Licence-blocked / rejected (not listed, not recommended, not auto-downloadable):** SF3D (Stability US$1M-revenue clause + HF gate), Hunyuan3D-2.1/MLX (Tencent EU/UK/South Korea exclusion + >1M MAU clause), Step1X-3D (27–29 GB/152 s/albedo-only), OpenLRM/Zero123++/InstantMesh/CRM/LGM/Wonder3D (CC-BY-NC/nvdiffrast/pickle/stale), and hosted cloud APIs (Tripo/Meshy/Rodin — violate local-only policy).

## Upstream model download policy

Model and weight metadata live on each engine descriptor under `modelDownload`
(`optIn`, `upstreamHost`, `upstreamRepository`, `modelRevision`,
`weightDownloadBytes`, `weightLicenseIdentifier`, `licenseNotes`, and pinned
`artifacts`). The Rust model manager (`src-tauri/src/harness/models.rs`)
enforces:

- **Opt-in acquisition:** Optional engines (`optIn: true`) are never downloaded
  automatically on startup; `install_engine_models` requires explicit
  user-initiated action (`userInitiated: true`) and hardware/resource preflight.
- **Direct upstream HTTPS without mirrors:** Downloads only target allowlisted
  official upstream HTTPS hosts (`huggingface.co`, `github.com`, and their
  official release/LFS hosts). Non-HTTPS URLs, mirror hosts (including
  `HF_ENDPOINT` overrides), credentials in URLs, and user-content query
  parameters are rejected.
- **Cancel, resume, repair, and remove:** Active downloads stream into
  `<artifact>.part` and preserve partial bytes on cancellation so subsequent
  attempts resume from the saved byte offset. `repair_engine_models` and
  `repair_runtime` re-verify intact weights and re-download missing or damaged
  artifacts; `remove_engine_models` and `uninstall_runtime` delete weights and
  runtime files without altering the user's local asset library.
- **Honest SHA-256 verification:** When an upstream artifact publishes a
  SHA-256 digest, downloaded files and archives are verified before atomic
  placement, and corrupt downloads are discarded immediately. When an optional
  upstream artifact does not provide a hash, Sculpt records `hashVerified: false`
  rather than inventing a digest. Archives are validated against path traversal
  and symlinks in a staging directory prior to extraction.
