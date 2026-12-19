# Sculpt `1.2.0` — Release Notes (Beta Pre-Release)

Sculpt is a free, MIT-licensed, local-first desktop application for an image-to-3D asset workflow: **Import & Prepare → Generate → Inspect & Refine → Library & Export**.

> **Local-only processing:** Images, foreground masks, prompts, generated meshes, refinements, review evidence, and library manifests stay on your device. There are no accounts, credits, cloud inference, cloud LLMs, telemetry, analytics, or automatic crash uploads. Network access is restricted to visible, user-initiated downloads of pinned upstream runtimes and model weights.

> **Upgrade note (Library Schema v4):** Opening an existing v1/v2/v3 library automatically upgrades `library.json` to **schema v4** and writes a pre-upgrade snapshot (`library.v*.bak.json`, e.g., `library.v3.bak.json`) before committing changes. Existing assets, sources, masks, and parent/child lineage are preserved.

---

## 1. Platform & Package Status

Sculpt separates **Desktop App Shell** validation from **Local AI Inference** validation:

| Target | Package Format | Desktop App Shell | Local AI Inference |
|---|---|---|---|
| **Windows x64** (`x86_64-pc-windows-msvc`) | `Sculpt_1.2.0_windows-x64-setup.exe` (NSIS per-user EXE) | Verified under Windows 11 ARM64 x64 emulation; native x64 CI/hardware pending | **Experimental / unverified** (TripoSR CUDA 12.6 opt-in; physical Windows x64 + NVIDIA GPU inference pending; TripoSR CPU unsupported) |
| **Windows ARM64** (`aarch64-pc-windows-msvc`) — **Beta** | `Sculpt_1.2.0_windows-arm64-setup.exe` (NSIS per-user EXE) | **Beta** — Verified natively on physical Snapdragon Windows 11 ARM64 (`mode=native-arm64`) | **Unsupported / unverified** (app-only Beta; see [Snapdragon ARM64 investigation](snapdragon-arm64.md)) |
| **Ubuntu 22.04 LTS x64** (`x86_64-unknown-linux-gnu`) — **Beta** | `Sculpt_1.2.0_ubuntu-22.04-x64.deb` (`.deb` only) | **Beta** — Config, verifier, install script, Xvfb launch check, and XDG recovery checks hardened; clean Ubuntu 22.04 x64 VM/CI `.deb` validation pending | **Experimental / unverified** on NVIDIA CUDA (`linux-x64-cuda`); **Unsupported** on CPU-only, ARM64, and non-Ubuntu distros |
| **macOS Apple Silicon** (`aarch64-apple-darwin`) — **Beta** | `Sculpt_1.2.0_macos-arm64.dmg` (`.app` / `.dmg`) | **Beta** — Ad-hoc signed (`-`); clean Mac `.dmg` retest & Developer ID notarization pending | **Beta** — Apple Silicon 16 GB+ Metal/MPS TripoSR prototype baseline; clean Mac retest pending |

**Deferred / not packaged in `1.2.0`:** Windows MSI, system-wide installer, Store/MSIX, portable ZIP; Linux AppImage, RPM, Snap, Flatpak, Arch, TAR.GZ, non-Ubuntu distros; macOS Intel (`x86_64`), Universal, `.pkg`, `.zip`; WSL2 standalone installer (WSL2 Ubuntu is documented for developer smoke checks only in [WSL2 Ubuntu developer guide](wsl2-ubuntu.md)).

---

## 2. What's New Since `1.0.5`

- **Library Schema v4, Thumbnails, Rename & Quarantine:**
  - Automatic fail-closed `v1`/`v2`/`v3` → `v4` migration with `library.v*.bak.json` pre-upgrade snapshots.
  - Editable display names (`rename`) without altering source files on disk.
  - Mesh-SHA-256-bound PNG thumbnails with an explicit **Stale** badge whenever geometry changes.
  - Non-destructive **Quarantine / Restore** (keeps all files on disk, blocks deletion until restored, adds a **Quarantined** filter) and lineage-safe **Delete** confirmation.
- **Hash-Bound Visual Review Gates:**
  - New **Review Gate** panel in **Inspector** storing per-asset checklists, preset fixed-camera viewport captures (`iso`, `front`, `back`, `left`, `right`, `top`, `current`), and approvals in `review.json` + `review-captures/`. Any mesh hash change marks prior approvals and captures **Stale**.
- **PLY and 3MF Export (Pure Rust):**
  - **PLY:** Binary little-endian PLY 1.0 with optional linear-to-sRGB vertex colours and up-axis control. Verified via headless **Blender 5.2.0 LTS** (`bpy.ops.wm.ply_import`).
  - **3MF:** OPC/ZIP archive (`unit="millimeter"`, Z-up bed placement, `<m:colorgroup>` sRGB colours, `mm`/`cm`/`in` input unit conversion). Verified via structural OPC/ZIP/XML checks. Note: Blender 5.2.0 LTS does not ship a built-in 3MF importer; verify STL/3MF in your slicer before printing.
- **Print-Preparation Mesh Toolbelt:**
  - Previewable non-destructive child-asset operations in **Refine geometry**: **fill boundary holes** (loops `<= 128`), **flat-base cut** (`0.01–0.40`), **voxel remesh** (`16–64` closed watertight occupancy shell with UV/detail-loss warning), and **wall thickness at print size** (explicitly reported as `Unknown` on open/oversized meshes).
- **Local Bas-Relief & Lithophane Mode:**
  - New **Relief mode** panel in **Sculpt stack** generating closed, flat-back GLB plaques (`rectangular`, `circular`, `oval`, `lithophane`) offline from image luminance. Neural depth mode allows only unbundled **Depth Anything V2 Small (Apache-2.0)** and refuses Base/Large CC-BY-NC checkpoints.
- **Evaluation, CI & Engine Gate Readiness:**
  - Added offline texture-projection / upscale evaluation (`docs/texture-evaluation-v1.2.md`; `xatlas` retained as default, `claimsPbr: false`).
  - Added repeatable target-evidence harness (`npm run evidence:verify`), verification-only artifact/checksum/SBOM/signing checks (`npm run artifacts:verify`), and Ubuntu `.deb` Xvfb launch hardening.
  - Froze the cross-engine benchmark protocol (`sculpt-cross-engine-protocol-v1`) and documented promotion/licence gates ([engine-promotion-v1.3.md](engine-promotion-v1.3.md)). **No new live AI engines were promoted in this release** — the default catalogue remains `triposr`, `trellis-2`, `trellis-cpp` (plus `demo`), all declaring `claimsPbr: false`.

---

## 3. Verification, Checksums & Known Limitations

- **Checksums, SBOM & Licenses:** Verify downloaded packages against the published `SHA256SUMS.txt` manifest before installation. An offline CycloneDX 1.5 dependency inventory is available via `npm run sbom:generate` (or the `Sculpt-SBOM` CI artifact), and full upstream terms live in [`THIRD_PARTY_NOTICES.md`](../THIRD_PARTY_NOTICES.md).
- **Signing & Notarization:** Windows NSIS installers are per-user (`currentUser`) and unsigned unless signed by the release maintainer; macOS builds use ad-hoc signing (`-`) unless signed and notarized with Apple Developer ID by the release maintainer.
- **Known Limitations:** See [System Requirements, Release Candidate Matrix & Known Issues](system-requirements-and-known-issues.md) for current GPU/VM/slicer validation gates, single-object reconstruction limits, unbundled optional model weights, and non-PBR material caveats.

---

## 4. Upgrade, Uninstall & Rollback

- Upgrading or uninstalling Sculpt removes only application binaries and preserves your library directory (`%LOCALAPPDATA%\com.sculpt.desktop\library\` on Windows, `~/.local/share/com.sculpt.desktop/library/` on Linux, `~/Library/Application Support/com.sculpt.desktop/library/` on macOS).
- Before downgrading to `1.0.5` or an older release that reads schema v3 only, restore `library.v3.bak.json` to `library.json` (with Sculpt closed) or keep a verified backup from **Local library → Back up library** (see [Library, recovery, and backup guide](library-and-backup.md)).

---

## 5. Support

- Report bugs or platform findings via [GitHub Issues](https://github.com/amateuristrying/Sculpt/issues/new).
- Attach a locally previewed diagnostic `.zip` from **Diagnostics & support** only if you choose to share environment/log details.
