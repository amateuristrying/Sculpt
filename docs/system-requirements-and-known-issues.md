# System Requirements, Release Candidate Matrix & Known Issues

This document records the release-candidate readiness freeze for Sculpt (`1.5.0`), covering target requirements, minimal package formats, verification status, signing/notarization state, known issues, rollback guidance, and support channels.

## 1. Platform & Package Support Matrix

Sculpt separates **Desktop App Shell** validation from **Local AI Inference** validation:

| Target | Package Format | Desktop App Shell | Local AI Inference | Minimum Requirements |
|---|---|---|---|---|
| **Windows x64** (`x86_64-pc-windows-msvc`) | NSIS per-user EXE (`*_windows-x64-setup.exe`) | Verified under x64 emulation; native x64 runner pending | **Experimental / unverified** (TripoSR CUDA 12.6 opt-in; physical Windows x64 + NVIDIA GPU inference pending; TripoSR CPU unsupported) | Windows 10/11 64-bit, 16 GB+ RAM, NVIDIA GPU with 6 GB+ dedicated VRAM + current driver (`nvcuda.dll`), 5 GB+ free disk |
| **Windows ARM64** (`aarch64-pc-windows-msvc`) | NSIS per-user EXE (`*_windows-arm64-setup.exe`) — **Beta** | Verified natively on physical Snapdragon (`mode=native-arm64`) | **Unsupported / unverified** (app-only Beta; see [Snapdragon ARM64 investigation](snapdragon-arm64.md)) | Windows 11 ARM64, 16 GB RAM (app shell, import, library, refinement, export, demo) |
| **Ubuntu 22.04 LTS x64** (`x86_64-unknown-linux-gnu`) | `.deb` only (`*_ubuntu-22.04-x64.deb`) — **Beta** | **Beta** (config, verifier, install script, XDG recovery, and UI checks verified locally; clean Ubuntu 22.04 x64 VM/CI `.deb` build & launch pending) | **Experimental / unverified** on NVIDIA CUDA (`linux-x64-cuda`); **Unsupported** on CPU-only, ARM64, and non-Ubuntu distros | Ubuntu 22.04 LTS x64, WebKitGTK 4.1 (`libwebkit2gtk-4.1-0`), GTK 3, 16 GB+ RAM, NVIDIA GPU with 6 GB+ VRAM + proprietary CUDA driver |
| **macOS Apple Silicon** (`aarch64-apple-darwin`) | `.app` / `.dmg` (`*_macos-arm64.dmg`) — **Beta** | **Beta** (ad-hoc signed; clean Mac `.dmg` retest & Developer ID notarization pending) | **Beta** (Apple Silicon 16 GB+ Metal/MPS TripoSR prototype baseline; clean Mac retest pending) | macOS 12.0+ on Apple Silicon (M1 or later), 16 GB+ unified memory (24 GB+ recommended for High), 5 GB+ free disk |
| **Ubuntu on WSL2** | None (no standalone package) | **Developer/Beta** | Developer smoke tests only (no bare-metal parity; no CUDA on Snapdragon `aarch64`) | See [WSL2 Ubuntu developer guide](wsl2-ubuntu.md) |

**Deferred / out-of-scope formats for initial release:** Windows MSI, system-wide installer, MSIX/Microsoft Store, portable ZIP; Linux AppImage, RPM, Snap, Flatpak, Arch, TAR.GZ, non-Ubuntu distros; macOS Intel (`x86_64`), Universal, `.pkg`, `.zip`.

## 2. Signing, Checksums & Supply-Chain Verification

- **SHA-256 Checksums:** CI generates `SHA256SUMS.txt` for every candidate package alongside an offline CycloneDX 1.5 SBOM (`npm run sbom:generate`), and verifies both via `npm run artifacts:verify` (`scripts/verify-release-artifacts.mjs`). Repeatable per-target evidence scripts are documented in [Target validation & artifact verification harness](target-validation-harness.md).
- **Signing & Notarization:** macOS builds currently use ad-hoc signing (`-`); Developer ID signing and Apple notarization are manual release steps performed by the human maintainer on macOS before public distribution. Windows NSIS installers are per-user (`installMode: "currentUser"`) and unsigned unless signed manually by the release maintainer.
- **No Automatic CI Publishing:** GitHub Actions (`.github/workflows/ci.yml`) runs with read-only `contents: read` permissions and `HF_HUB_OFFLINE=1` / `TRANSFORMERS_OFFLINE=1`, retaining candidate artifacts for 14 days for human review only.
- **Licenses:** Sculpt application code is MIT-licensed ([`LICENSE`](../LICENSE)). Third-party model weights, Python/Rust/npm packages, and optional engine dependencies retain their upstream licenses; see [`THIRD_PARTY_NOTICES.md`](../THIRD_PARTY_NOTICES.md) and [`docs/security-and-licensing.md`](security-and-licensing.md).

## 3. Known Issues & Explicit Limitations

1. **Physical NVIDIA GPU inference unverified on Windows x64 & Ubuntu 22.04 x64:** TripoSR CUDA 12.6 (`torch==2.8.0+cu126`) and TRELLIS.2 (`trellis-2`, 24 GB+ VRAM) are pinned and tested against worker protocol/probes/lockfiles, but live end-to-end GPU inference and downstream export on physical Windows x64 and Ubuntu 22.04 x64 NVIDIA hardware remain pending.
2. **Windows ARM64 is app-only Beta:** No local AI reconstruction engine runs end-to-end on 16 GB Snapdragon Windows ARM64 hardware today (`trellis-cpp` full 10-model CPU inference requires 32 GB+ RAM; PyTorch/DirectML/ExecuTorch lack `win_arm64` wheels; Vulkan/Hexagon HTP SDK/op support is incomplete).
3. **Ubuntu 22.04 x64 clean `.deb` build & macOS `.dmg` retest pending:** Clean VM/CI `.deb` installation/launch and physical clean-Mac `.dmg` retest + Developer ID notarization remain pending target runners/hardware.
4. **External 3D-print slicer inspection pending:** GLB, OBJ+MTL+PNG sidecars, and binary STL have been validated headlessly in Blender 5.2.0 LTS, whereas dedicated external slicer testing (PrusaSlicer/OrcaSlicer/Cura/Bambu Studio) remains pending. STL carries geometry only and does not guarantee watertightness or printability.
5. **Model & material scope:** TripoSR reconstructs a single isolated object and infers unseen back surfaces; cluttered scenes, thin structures, occlusion, and transparent/reflective surfaces can degrade geometry. Outputs are vertex-color or baked color-texture (`claimsPbr: false`), not full PBR unless an engine generates valid diffuse + normal + roughness + metallic channels.

## 4. Install, Uninstall, Rollback & Upgrade Safety

- **Per-target installation & uninstall:**
  - **Windows (x64 & ARM64 Beta):** Run `Sculpt_<version>_windows-x64-setup.exe` or `Sculpt_<version>_windows-arm64-setup.exe` (per-user NSIS installer under `%LOCALAPPDATA%\Sculpt`, no admin elevation required). Uninstall via Windows **Settings → Apps** or `uninstall.exe`.
  - **Ubuntu 22.04 LTS x64 (Beta):** `sudo apt-get update && sudo apt-get install -y ./Sculpt_<version>_ubuntu-22.04-x64.deb`; uninstall via `sudo apt-get remove -y sculpt`.
  - **macOS Apple Silicon (Beta):** Open `Sculpt_<version>_macos-arm64.dmg` and drag `Sculpt.app` to Applications; move `Sculpt.app` to Trash to uninstall.
- **User data separation:** Uninstalling the NSIS or `.deb` package removes application binaries while preserving `%LOCALAPPDATA%\com.sculpt.desktop\` (Windows) or `~/.local/share/com.sculpt.desktop/` (Linux).
- **Library schema v3 migrations:** Upgrading from schema v1 or v2 automatically writes a pre-migration backup (`library.v1.bak.json` / `library.v2.bak.json`). Before downgrading to an older Sculpt build, create a verified backup via **Local library → Back up library** (see [Library, recovery, and backup guide](library-and-backup.md)).
- **Independent rollback:** Application binaries, `.sculpt-runtime/` environments, and saved libraries are stored independently so runtime repair/removal never deletes saved user assets.

## 5. Support & Diagnostic Bundles

- **Channel:** [GitHub Issues](https://github.com/amateuristrying/Sculpt/issues/new)
- **Privacy-safe diagnostics:** Use **Diagnostics & support** inside Sculpt to preview, customize redactions, and export a local `.zip` containing environment, hardware, engine catalogue, aggregate library counts, and sanitized logs (excluding images, masks, prompts, 3D geometry, and secrets by default). Nothing is ever uploaded automatically. See [Diagnostics & Support](diagnostics-and-support.md) and [Release notes (`1.5.0`)](release-notes.md).
