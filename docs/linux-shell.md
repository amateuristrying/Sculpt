# Sculpt Ubuntu 22.04 LTS x64 Desktop Shell (`.deb`)

**Ubuntu 22.04 LTS x64 (`x86_64-unknown-linux-gnu`, `.deb` package)** is the sole initial Linux target for Sculpt, built with Tauri 2, WebKitGTK 4.1, Rust, React, TypeScript, and React Three Fiber.

> **Current scope (App Shell vs Local AI Inference):**
> - **Packaging target:** `.deb` only (`src-tauri/tauri.linux.conf.json`). AppImage, RPM, Snap, Flatpak, Arch, and other Linux distributions are **not supported or packaged**.
> - **Desktop App Shell (`Beta`):** Tauri `.deb` packaging configuration, Linux hardware discovery/engine catalog unit tests, `.deb` bundle verifier unit tests, Playwright UI smoke tests, CI/artifact hygiene checks (`npm run ci:hygiene`), and the `ubuntu-22.04` GitHub Actions job (`Sculpt-Ubuntu-22.04-x64-shell` with `SHA256SUMS.txt`, retained 14 days for human review with no auto-release) are implemented. Clean Ubuntu 22.04 VM / CI `.deb` build, install, and desktop launch verification remain **pending** execution on an Ubuntu 22.04 host/runner.
> - **Local AI Inference:** TripoSR on Ubuntu 22.04 x64 + NVIDIA CUDA (`linux-x64-cuda`, `torch==2.8.0+cu126` pinned in `backend/requirements.linux-cuda.lock` under x86_64 ELF Python 3.11 `linux-x86_64`) and the opt-in **TRELLIS.2** experiment (`trellis-2`, `backend/engines/trellis2.json`, `24 GB+` VRAM, `32 GB+` RAM, compiled CUDA operators in `backend/requirements.trellis2-linux-cuda.txt`) are configured as opt-in **Experimental / unverified**; live end-to-end GPU weight inference and export on physical Ubuntu 22.04 x64 + NVIDIA GPU hardware remain **pending** (**not** promoted to Supported). CPU-only Ubuntu machines, non-CUDA GPUs, and Linux ARM64 remain `Unsupported` with zero silent CPU fallback.

## Ubuntu 22.04 x64 TripoSR profile (`linux-x64-cuda`)

Ubuntu 22.04 x64 Local AI Inference remains **Experimental / unverified** until clean Ubuntu 22.04 x64 `.deb` install, real TripoSR NVIDIA CUDA inference, cancellation, persistence, and downstream export pass on target hardware:

- **Opt-in Experimental TripoSR (`linux-x64-cuda`) requirements:**
  - Ubuntu 22.04 LTS x64 (`x86_64-unknown-linux-gnu`)
  - `16 GB+` physical RAM (`3.0 GB+` live available RAM headroom; `~4.5 GB` working RAM estimate)
  - NVIDIA GPU with `6 GB+` dedicated VRAM (`8 GB` recommended) and proprietary NVIDIA CUDA driver (`libcuda.so.1` / `nvidia-smi` / `/proc/driver/nvidia/version`)
  - `5 GB+` free disk space (`~1.8 GB` model download / `~5.0 GB` installed footprint)
  - Isolated x86_64 ELF Python 3.11 (`linux-x86_64`) virtual environment with `torch==2.8.0+cu126` (`backend/requirements.linux-cuda.lock`, 74 hash-pinned packages)
- **TripoSR CPU fallback:** Explicitly `Unsupported` (`validationStatus: "unsupported"`); Sculpt never silently falls back from CUDA to CPU.
- **Current blockers preventing promotion to `Supported`:**
  1. **Clean Ubuntu 22.04 x64 VM / CI `.deb` validation:** Building, installing (`apt-get install`), launching, and uninstalling the `.deb` on Ubuntu 22.04 x64 (plus native `x86_64-unknown-linux-gnu` Rust `#[cfg(unix)]` test execution) remain pending an Ubuntu 22.04 x64 host or `ubuntu-22.04` CI runner.
  2. **Physical Ubuntu 22.04 x64 + NVIDIA GPU inference proof:** Downloading `requirements.linux-cuda.lock` CUDA 12.6 wheels and running real TripoSR weight generation, cancellation, library persistence, and GLB/STL export remain pending physical Ubuntu x64 + NVIDIA GPU hardware.

## Ubuntu 22.04 Beta acceptance matrix

| Target / configuration | Expected status | Evidence & limits |
|---|---|---|
| Ubuntu 22.04 LTS x64 Desktop App Shell (`.deb`) | **Beta** (pending clean VM/CI run) | `.deb`-only config, ELF64/`dpkg-deb` verifier, `scripts/verify-ubuntu-deb-install.sh`, XDG storage/locking/process-group recovery tests, and `ubuntu-22.04` CI wiring verified locally; clean VM/CI `.deb` build, install, and launch pending |
| Ubuntu 22.04 x64 + NVIDIA GPU (`>= 6 GB` VRAM, CUDA driver, `>= 16 GB` RAM) | **Experimental / unverified** (opt-in) | `requirements.linux-cuda.lock` (`torch==2.8.0+cu126`), ELF64 `x86_64` / `linux-x86_64` ABI checks, `nvidia-smi` VRAM probe, supervision, and XDG reopen/refine/GLB/STL tests pass; live GPU inference pending physical hardware |
| Ubuntu 22.04 x64 + NVIDIA GPU missing CUDA driver (`libcuda.so.1` / `nvidia-smi` absent) | **Unsupported** (`DriverMissing`) | Surfaced with explicit CUDA driver remediation; setup and inference remain blocked |
| Ubuntu 22.04 x64 + NVIDIA GPU `< 6 GB` VRAM or low RAM/disk headroom | **Insufficient resources** | Preflight blocks setup and generation with detected vs required resource details |
| Ubuntu 22.04 x64 + AMD / Intel / Mesa `llvmpipe` Vulkan only | **Unsupported** | Hardware detection stays separate from TripoSR support; Workspace Demo remains recommended |
| Ubuntu 22.04 CPU-only & Linux ARM64 (`aarch64`) | **Unsupported** | Zero silent CPU fallback; `linux-x64-cuda` rejects `arm64` ELF Python executables |
| Other Linux distros & deferred packages | **Unsupported / deferred** | No support claimed for Ubuntu 20.04/24.04, Debian, Fedora, Arch, AppImage, RPM, Snap, or Flatpak |
| WSL2 (`Ubuntu-22.04`) | **Developer/Beta** | Pure-Python/POSIX smoke checks (`scripts/wsl2-smoke.sh`) verified on `Ubuntu-22.04` `aarch64`; no standalone package or bare-metal parity |

## System prerequisites (Ubuntu 22.04 LTS x64)

### Build prerequisites

Building the Tauri 2 desktop shell from source on Ubuntu 22.04 LTS (`jammy`) requires WebKitGTK 4.1 development headers (from Ubuntu's `universe` repository) and native build tools:

```sh
sudo apt-get update
sudo apt-get install -y \
  libwebkit2gtk-4.1-dev \
  build-essential \
  curl \
  wget \
  file \
  libxdo-dev \
  libssl-dev \
  libayatana-appindicator3-dev \
  librsvg2-dev \
  patchelf \
  xvfb
```

Also install:
- Node.js 22+
- Stable Rust toolchain with `rustfmt` and target `x86_64-unknown-linux-gnu`

> **Minimal Ubuntu 22.04 images:** If `apt-get` cannot locate `libwebkit2gtk-4.1-dev` or `libwebkit2gtk-4.1-0`, ensure Ubuntu's `universe` repository is enabled (`sudo add-apt-repository universe && sudo apt-get update`).

### Clean-machine `.deb` runtime dependencies

`src-tauri/tauri.linux.conf.json` intentionally omits a manual `deb.depends` array so `tauri-bundler` auto-computes exact shared library dependencies (`libwebkit2gtk-4.1-0`, `libgtk-3-0`, `libc6`, and GTK/GLib/OpenSSL runtime libraries). Installing the `.deb` via `apt-get install` resolves them automatically after `sudo apt-get update`:

```sh
sudo apt-get update
sudo apt-get install -y ./src-tauri/target/x86_64-unknown-linux-gnu/release/bundle/deb/Sculpt_<version>_amd64.deb
```

### Display, GPU, and driver prerequisites

- **Desktop display & WebGL viewport:** Requires an X11 or Wayland desktop session with working OpenGL/EGL (`libgl1`, `libegl1`, and Mesa DRI or vendor GPU drivers) so WebKitGTK 4.1 and the Three.js viewport can initialize.
- **NVIDIA proprietary driver notes:** For CUDA hardware visibility (`nvidia-smi` / `/proc/driver/nvidia/version` and `libcuda.so.1`), install the Ubuntu-supported NVIDIA proprietary driver for your GPU. If WebKitGTK 4.1 (`2.42+`/`2.50+`) encounters blank window rendering or GBM/DMABUF errors on certain NVIDIA driver or headless Xvfb setups, launch with `WEBKIT_DISABLE_DMABUF_RENDERER=1 sculpt`.
- **Vulkan loader / ICD:** Sculpt's Linux hardware probe checks `/usr/share/vulkan/icd.d` and `libvulkan.so.1` (`libvulkan1` package). Vulkan/NVIDIA driver visibility alone never promotes TripoSR to Supported.
- **Scope boundary:** Only **Ubuntu 22.04 LTS x64 (`.deb`)** is targeted. No support is claimed for Ubuntu 20.04/24.04, Debian, Fedora, Arch, AppImage, RPM, Snap, or Flatpak. WSL2 Ubuntu (`Ubuntu-22.04`) is a developer/Beta environment only with no standalone package or bare-metal parity; see [WSL2 Ubuntu developer guide](wsl2-ubuntu.md).

## Build, verify, and install on Ubuntu 22.04

```sh
npm ci
npm test
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo test --manifest-path src-tauri/Cargo.toml --target x86_64-unknown-linux-gnu --locked
npm run desktop:build -- --target x86_64-unknown-linux-gnu --bundles deb
npm run desktop:verify:linux-x64
```

This produces the Debian package at:

```text
src-tauri/target/x86_64-unknown-linux-gnu/release/bundle/deb/Sculpt_<version>_amd64.deb
```

Verify clean `.deb` installation, `ldd` shared-library resolution, desktop launch (`xvfb-run` when headless), `sculpt.log` creation, and clean `apt-get remove` (preserving user `library.json`) on an Ubuntu 22.04 x64 VM:

```sh
bash scripts/verify-ubuntu-deb-install.sh ./src-tauri/target/x86_64-unknown-linux-gnu/release/bundle/deb/Sculpt_<version>_amd64.deb
```

Or run the steps manually:

```sh
sudo apt-get update
sudo apt-get install -y ./src-tauri/target/x86_64-unknown-linux-gnu/release/bundle/deb/Sculpt_<version>_amd64.deb
sculpt
sudo apt-get remove -y sculpt
```

## Bundle verification (`scripts/verify-linux-bundle.mjs`)

`npm run desktop:verify:linux-x64` verifies:

- `src-tauri/tauri.linux.conf.json` configures `targets: ["deb"]`, PNG icons, `section: "graphics"`, `priority: "optional"`, and leaves `deb.depends` unset so shared libraries are auto-computed.
- The compiled `sculpt` binary is an ELF64 `x86_64` (`0x3e`) executable with zero foreign-architecture ELF helper binaries.
- Only `.deb` bundles are produced (rejecting unexpected `appimage/`, `rpm/`, `snap/`, or `flatpak/` bundle directories).
- `dpkg-deb -f` reports matching version, `amd64` architecture, `graphics` section, `optional` priority, and WebKitGTK 4.1 (`libwebkit2gtk-4.1-0`) + GTK 3 (`libgtk-3-0`) dependencies (rejecting legacy WebKitGTK 4.0).
- `dpkg-deb -c` confirms `/usr/bin/sculpt`, the `.desktop` entry under `/usr/share/applications/`, PNG hicolor icons under `/usr/share/icons/hicolor/`, and all 23 `LICENSE` and `backend/` resources.

## Linux storage, locking, and worker recovery

Packaged Linux builds follow XDG user directories (`$XDG_DATA_HOME/com.sculpt.desktop/`, defaulting to `~/.local/share/com.sculpt.desktop/`):

- `library/` — versioned local asset library (`library.json` schema v3, `library.v*.bak.json`, `.library.lock`, `sources/`, `masks/`, `jobs/`)
- `library-development/` — separate library directory used by debug/dev builds
- `logs/sculpt.log` — bounded privacy-safe desktop shell lifecycle log (rotates to `sculpt.prev.log` at 2 MB; excludes user images, masks, prompts, and personal file names)
- `runtime/` — reserved for local inference runtime files (`~/.local/share/com.sculpt.desktop/runtime/` in packaged builds, `.sculpt-runtime/` in debug builds, or `SCULPT_RUNTIME_DIR`)

See [library, recovery, and backup guide](library-and-backup.md) for schema migrations, integrity verification, and backup/restore steps.

Linux process supervision and library recovery guarantees:

- **Worker process-group cleanup:** Rust spawns workers and runtime installers in their own POSIX process group (`process_group(0)`), redirects library `stdout` to `stderr` (`worker.log` / `setup.log`), bounds `stdout` NDJSON lines, and sends `SIGTERM` followed by `SIGKILL` to `-pgid` on cancellation, timeout, or drop so child and grandchild processes cannot remain orphaned. `worker.py` and `setup_runtime.py` also run parent-death watchdogs (`SCULPT_PARENT_PID`) that terminate their group if the host exits abruptly.
- **Atomic writes & `.library.lock` recovery:** `library.json` and generated artifacts write to temporary files with `0600` permissions (`O_NOFOLLOW`), flush file and directory descriptors (`sync_all`), and commit via POSIX `rename` (`atomic_replace`). `.library.lock` uses non-blocking `flock(LOCK_EX | LOCK_NB)` with `O_NOFOLLOW`; if a previous app process crashes or is killed (`SIGKILL`), the Linux kernel releases the `flock` immediately and the next `Library::open` marks leftover `Running` jobs as `Interrupted` without manual lock deletion.
- **Symlink & repair boundaries:** Symlinked library roots, `.library.lock`, `library.json`, `sources/`, `jobs/`, `mesh.glb`, or `scene-cache.npz` are rejected (`O_NOFOLLOW`), while symlinked ancestor directories outside the library (such as a symlinked `XDG_DATA_HOME`) resolve cleanly. Tampered/missing weights, `TripoSR` files, or wrong-architecture `venv/bin/python` trigger `repair` state (`uninstall_runtime_files(..., keep_models=true)` preserves `models/` and `package-cache/`).
