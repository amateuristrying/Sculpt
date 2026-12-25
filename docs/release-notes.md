# Sculpt `1.5.0` — Release Notes (Beta Pre-Release)

Sculpt is a free, MIT-licensed, local-first desktop application for an image-to-3D asset workflow: **Import & Prepare → Generate → Inspect & Refine → Library & Export**.

> **Local-only processing:** Images, foreground masks, prompts, generated meshes, refinements, review evidence, fit reports, and library manifests stay on your device. There are no accounts, credits, cloud inference, cloud LLMs, telemetry, analytics, or automatic crash uploads. Network access is restricted to visible, user-initiated downloads of pinned upstream runtimes and model weights.

> **Upgrade note (Library Schema v4):** Opening an existing v1/v2/v3 library automatically upgrades `library.json` to **schema v4** and writes a pre-upgrade snapshot (`library.v*.bak.json`, e.g., `library.v3.bak.json`) before committing changes. Existing assets, sources, masks, and parent/child lineage are preserved.

---

## 1. Platform & Package Status

Sculpt separates **Desktop App Shell** validation from **Local AI Inference** validation:

| Target | Package Format | Desktop App Shell | Local AI Inference |
|---|---|---|---|
| **Windows x64** (`x86_64-pc-windows-msvc`) | `Sculpt_1.5.0_windows-x64-setup.exe` (NSIS per-user EXE) | Verified under Windows 11 ARM64 x64 emulation; native x64 CI/hardware pending | **Experimental / unverified** (TripoSR CUDA 12.6 opt-in; physical Windows x64 + NVIDIA GPU inference pending; TripoSR CPU unsupported) |
| **Windows ARM64** (`aarch64-pc-windows-msvc`) — **Beta** | `Sculpt_1.5.0_windows-arm64-setup.exe` (NSIS per-user EXE) | **Beta** — Verified natively on physical Snapdragon Windows 11 ARM64 (`mode=native-arm64`) | **Unsupported / unverified** (app-only Beta; re-evaluated 2026-12-20 in [ARM64 re-evaluation](https://github.com/amateuristrying/Sculpt/blob/v1.5.0/docs/arm64-reevaluation-v1.5.md)) |
| **Ubuntu 22.04 LTS x64** (`x86_64-unknown-linux-gnu`) — **Beta** | `Sculpt_1.5.0_ubuntu-22.04-x64.deb` (`.deb` only) | **Beta** — Config, verifier, install script, Xvfb/DBus/software-GL launch check, and XDG recovery checks hardened; clean Ubuntu 22.04 x64 VM/CI `.deb` validation pending | **Experimental / unverified** on NVIDIA CUDA (`linux-x64-cuda`); **Unsupported** on CPU-only, ARM64, and non-Ubuntu distros |
| **macOS Apple Silicon** (`aarch64-apple-darwin`) — **Beta** | `Sculpt_1.5.0_macos-arm64.dmg` (`.app` / `.dmg`) | **Beta** — Ad-hoc signed (`-`); clean Mac `.dmg` retest & Developer ID notarization pending | **Beta** — Apple Silicon 16 GB+ Metal/MPS TripoSR prototype baseline; clean Mac retest pending |

**Deferred / not packaged in `1.5.0`:** Windows MSI, system-wide installer, Store/MSIX, portable ZIP; Linux AppImage, RPM, Snap, Flatpak, Arch, TAR.GZ, non-Ubuntu distros; macOS Intel (`x86_64`), Universal, `.pkg`, `.zip`; WSL2 standalone installer (WSL2 Ubuntu is documented for developer smoke checks only in [WSL2 Ubuntu developer guide](https://github.com/amateuristrying/Sculpt/blob/v1.5.0/docs/wsl2-ubuntu.md)).

---

## 2. What's New Since `1.2.0`

- **Shared Typed Operations Catalogue (`sculpt-operations-v1`):**
  - Compiled canonical catalogue (`15` local-only operations) shared across the React UI, Rust/Tauri host, headless CLI, and Python workers (`backend/operations/catalogue-v1.json`).
  - Rejects remotely downloaded executable descriptors, unknown/cloud operations, unsupported surfaces/engines, busy job slots, stale mesh hashes, and oversized meshes before any worker launches.
- **Headless Local CLI (`sculpt-cli`):**
  - Native Rust binary exposing `health`, `models`, `ops`, `profiles`, `generate`, `inspect`, `export` (`glb`, `obj`, `stl`, `ply`, `3mf`), and `turnaround-fit` with JSON stdout and deterministic exit codes (`0` ok, `1` error, `2` usage/refused).
  - Hard-refuses `cloud`, `upload`, `telemetry`, `login`, `sync`, and `publish` (`exit 2`, `CLOUD_FORBIDDEN`), and never silently substitutes demo output when no real worker runtime is installed.
- **Per-View Fit Report & Holdout Contract:**
  - Pure-Rust software orthographic renderer evaluating silhouette IoU, symmetric outline distance, normal angle, and roughness delta separately in the new **Inspector → Per-View Fit** panel.
  - Excludes the chosen holdout view from fitting, keeps missing maps explicitly `unknown`, persists `fit-report.json` bound to exact image/mask/mesh SHA-256 hashes, and marks evidence `stale` when geometry changes.
- **Turnaround-Sheet Intake & Fit-After-Generate Prototype:**
  - Local 3/4-view sheet splitter (JPEG EXIF orientation + foreground column-gap detection, explicit `refused` when ambiguous, optional user-labelled equal-width fallback) and bounded non-holdout axis-scale fitter preserving UVs, vertex colours, normals, and glTF materials into a new child asset with zero external LLM calls.
- **Clean-Room Brush Correction:**
  - Copied-mesh `smooth`, `move`, and `inflate` strokes with SHA/version binding at stroke start (`STALE_STROKE` rejected before allocation), face/memory/time preflight caps, delta-based byte-budgeted undo, separate `brush-draft.glb`/`brush-draft.json` autosaves, and versioned child-asset commit leaving parent bytes unchanged.
- **Resumable Per-Object Stage Cache & Triangle-Budget Export Profiles:**
  - Dependency-keyed per-object stage caching (`scene_stage.rs`) decoupled from node placement transforms so failed siblings never rerun successful ones; full multi-node scene composition and merged GLB export remain deferred pending demand.
  - Configurable QEM triangle-budget export profiles (`preview_light` 10k, `web_balanced` 30k, `detail_high` 100k, `print_raw` uncapped) via `sculpt-cli profiles` / `export --profile <id>`, explicitly labelled `isRetopologized: false` and `isGameReady: false`.
- **Evidence-Backed Evaluations & Honest Gates:**
  - Added multi-view confidence-weighted solver evaluation spike (`defer` pending licence-cleared multi-view engine/feeder; [multiview-and-staging-v1.5.md](https://github.com/amateuristrying/Sculpt/blob/v1.5.0/docs/multiview-and-staging-v1.5.md)).
  - Re-evaluated Windows ARM64 Snapdragon on `2026-12-20` ([arm64-reevaluation-v1.5.md](https://github.com/amateuristrying/Sculpt/blob/v1.5.0/docs/arm64-reevaluation-v1.5.md)) — remains **app-only Beta**.
  - Documented quad-retopology / Blender / USDZ-before-FBX route decisions ([retopology-and-export-profiles.md](https://github.com/amateuristrying/Sculpt/blob/v1.5.0/docs/retopology-and-export-profiles.md)) and operations/CLI usage ([operations-and-cli.md](https://github.com/amateuristrying/Sculpt/blob/v1.5.0/docs/operations-and-cli.md)).
  - **No new live AI engines were promoted in this release** — the default catalogue remains `triposr`, `trellis-2`, `trellis-cpp` (plus `demo`), all declaring `claimsPbr: false`.

---

## 3. Verification, Checksums & Known Limitations

- **Checksums, SBOM & Licenses:** Verify downloaded packages against the published `SHA256SUMS.txt` manifest before installation. An offline CycloneDX 1.5 dependency inventory is available via `npm run sbom:generate` (or the `Sculpt-SBOM` CI artifact), and full upstream terms live in [`THIRD_PARTY_NOTICES.md`](https://github.com/amateuristrying/Sculpt/blob/v1.5.0/THIRD_PARTY_NOTICES.md).
- **Signing & Notarization:** Windows NSIS installers are per-user (`currentUser`) and unsigned unless signed by the release maintainer; macOS builds use ad-hoc signing (`-`) unless signed and notarized with Apple Developer ID by the release maintainer.
- **Known Limitations:** See [System Requirements, Release Candidate Matrix & Known Issues](https://github.com/amateuristrying/Sculpt/blob/v1.5.0/docs/system-requirements-and-known-issues.md) for current GPU/VM/slicer validation gates, single-object reconstruction limits, unbundled optional model weights, interactive 3D raycast brush painting follow-up, and non-PBR material caveats.

---

## 4. Upgrade, Uninstall & Rollback

- Upgrading or uninstalling Sculpt removes only application binaries and preserves your library directory (`%LOCALAPPDATA%\com.sculpt.desktop\library\` on Windows, `~/.local/share/com.sculpt.desktop/library/` on Linux, `~/Library/Application Support/com.sculpt.desktop/library/` on macOS).
- Before downgrading to `1.0.5` or an older release that reads schema v3 only, restore `library.v3.bak.json` to `library.json` (with Sculpt closed) or keep a verified backup from **Local library → Back up library** (see [Library, recovery, and backup guide](https://github.com/amateuristrying/Sculpt/blob/v1.5.0/docs/library-and-backup.md)).

---

## 5. Support

- Report bugs or platform findings via [GitHub Issues](https://github.com/amateuristrying/Sculpt/issues/new).
- Attach a locally previewed diagnostic `.zip` from **Diagnostics & support** only if you choose to share environment/log details.
