# Sculpt `1.0.5` — Release Notes

Sculpt is a free, MIT-licensed, local-first desktop application for an image-to-3D asset workflow: **Import & Prepare → Generate → Inspect & Refine → Library & Export**.

> **Local-only processing:** Images, foreground masks, prompts, generated meshes, refinements, and library manifests stay on your device. There are no accounts, credits, cloud inference, cloud LLMs, telemetry, analytics, or automatic crash uploads. Network access is restricted to visible, user-initiated downloads of pinned upstream runtimes and model weights.

---

## 1. Platform & Package Status

Sculpt separates **Desktop App Shell** validation from **Local AI Inference** validation:

| Target | Package Format | Desktop App Shell | Local AI Inference |
|---|---|---|---|
| **Windows x64** (`x86_64-pc-windows-msvc`) | `Sculpt_1.0.5_windows-x64-setup.exe` (NSIS per-user EXE) | Verified under Windows 11 ARM64 x64 emulation (clean install, upgrade/re-install, launch, uninstall); native x64 CI/hardware pending | **Experimental / unverified** (TripoSR CUDA 12.6 opt-in; physical Windows x64 + NVIDIA GPU inference pending; TripoSR CPU unsupported) |
| **Windows ARM64** (`aarch64-pc-windows-msvc`) — **Beta** | `Sculpt_1.0.5_windows-arm64-setup.exe` (NSIS per-user EXE) | **Beta** — Verified natively on physical Snapdragon Windows 11 ARM64 (`mode=native-arm64`) | **Unsupported / unverified** (app-only Beta; see [Snapdragon ARM64 investigation](snapdragon-arm64.md)) |
| **Ubuntu 22.04 LTS x64** (`x86_64-unknown-linux-gnu`) — **Beta** | `Sculpt_1.0.5_ubuntu-22.04-x64.deb` (`.deb` only) | **Beta** — Config, verifier, install script, and XDG recovery checks pass; clean Ubuntu 22.04 x64 VM/CI `.deb` build & launch pending | **Experimental / unverified** on NVIDIA CUDA (`linux-x64-cuda`); **Unsupported** on CPU-only, ARM64, and non-Ubuntu distros |
| **macOS Apple Silicon** (`aarch64-apple-darwin`) — **Beta** | `Sculpt_1.0.5_macos-arm64.dmg` (`.app` / `.dmg`) | **Beta** — Ad-hoc signed (`-`); clean Mac `.dmg` retest & Developer ID notarization pending | **Beta** — Apple Silicon 16 GB+ Metal/MPS TripoSR prototype baseline; clean Mac retest pending |

**Deferred / not packaged in `1.0.5`:** Windows MSI, system-wide installer, Store/MSIX, portable ZIP; Linux AppImage, RPM, Snap, Flatpak, Arch, TAR.GZ, non-Ubuntu distros; macOS Intel (`x86_64`), Universal, `.pkg`, `.zip`; WSL2 standalone installer (WSL2 Ubuntu is documented for developer smoke checks only in [WSL2 Ubuntu developer guide](wsl2-ubuntu.md)).

---

## 2. Highlights Included in `1.0.5`

- **Hardware Discovery & Engine Catalogue:** Separate OS/CPU/RAM/storage/GPU/NPU detection and per-backend probes (`Metal`, `CUDA`, `DirectML`, `WinML`, `Vulkan`, `QNN/HTP`, `CPU`), task- and device-aware recommendations, and explicit resource preflight checks without silent CPU downgrade.
- **Opt-In Model & Runtime Management:** TripoSR baseline (`VAST-AI-Research/TripoSR`) plus opt-in **Experimental** adapters for `trellis-2` (Linux x64 24 GB+ VRAM CUDA) and community `trellis-cpp` (`pwilkin/trellis.cpp` Q4 GGUF, distinct from Microsoft's official Python runtime), alongside the zero-dependency **Workspace Demo**.
- **Guided Image & Mask Preparation:** EXIF-aware PNG/JPG/WEBP import preserving original source bytes and SHA-256 identity, input quality tips, source-bound versioned foreground masks (`Add` / `Erase` / `Undo` / `Reset`), and explicit background preservation.
- **Inspect & Non-Destructive Refinement:** Interactive 3D viewport (material, wireframe, points, technical views), mesh-health diagnostics (reporting unmeasured checks truthfully as `Unknown`), live preview, Taubin smoothing, fragment removal, QEM decimation, scale/up-axis/rotation/normal correction, and optional 1K/2K color texture baking.
- **Versioned Library (Schema v3) & Exports:** Atomic writes, `.library.lock` recovery, automatic v1/v2 → v3 migration with pre-upgrade backups (`library.v*.bak.json`), SHA-256 integrity checks, verified folder backups, and native export to **GLB** (with truthful PBR vs colour-only status), **OBJ + MTL + PNG sidecars**, and **binary STL** (explicit `mm`/`cm`/`in` and `Auto` / `Y-up → Z-up` / `Keep Z-up`).
- **Privacy-Safe Diagnostics & Supply-Chain Transparency:** Previewable, redactable `.zip` diagnostic bundle, offline CycloneDX 1.5 SBOM (`npm run sbom:generate`), and complete upstream license notices ([`THIRD_PARTY_NOTICES.md`](../THIRD_PARTY_NOTICES.md)).

---

## 3. Verification, Checksums & Known Limitations

- **Checksums & SBOM:** Verify downloaded packages against the published `SHA256SUMS.txt` manifest before installation. An offline CycloneDX 1.5 dependency inventory is available via `npm run sbom:generate` (or the `Sculpt-SBOM` CI artifact).
- **Signing & Notarization:** Windows NSIS installers are per-user (`currentUser`) and unsigned unless signed by the release maintainer; macOS builds use ad-hoc signing (`-`) unless signed and notarized with Apple Developer ID by the release maintainer.
- **Known Limitations:** See [System Requirements, Release Candidate Matrix & Known Issues](system-requirements-and-known-issues.md) for current GPU/VM/slicer validation gates, single-object reconstruction limits, and non-PBR material caveats.

---

## 4. Upgrade, Uninstall & Rollback

- Upgrading or uninstalling Sculpt removes only application binaries and preserves your library directory (`%LOCALAPPDATA%\com.sculpt.desktop\library\` on Windows, `~/.local/share/com.sculpt.desktop/library/` on Linux, `~/Library/Application Support/com.sculpt.desktop/library/` on macOS).
- Before downgrading to an older release that does not read schema v3 libraries, create a backup from **Local library → Back up library** (see [Library, recovery, and backup guide](library-and-backup.md)).

---

## 5. Support

- Report bugs or platform findings via [GitHub Issues](https://github.com/amateuristrying/Sculpt/issues/new).
- Attach a locally previewed diagnostic `.zip` from **Diagnostics & support** only if you choose to share environment/log details.
