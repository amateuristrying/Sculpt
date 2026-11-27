# Sculpt WSL2 Ubuntu Developer Guide

**WSL2 (`Ubuntu-22.04`)** is a **Developer / Beta** testing environment for Sculpt, **not** an end-user distribution target and **not** equivalent to bare-metal Ubuntu 22.04 LTS x64. There is no standalone WSL2 package, and WSL2 test results never replace clean bare-metal/VM Ubuntu 22.04 x64 `.deb` validation or physical NVIDIA GPU inference validation.

> **Current WSL2 scope & parity boundary:**
> - **Support classification:** `Developer/WSL2` only (no standalone installer or bare-metal parity claim).
> - **Target distro:** `Ubuntu-22.04` (`Ubuntu 22.04.5 LTS`, Jammy Jellyfish) running under **WSL 2**.
> - **x64 vs ARM64 hosts:**
>   - On **Windows x64 + NVIDIA GPU** hosts (with a WSL2-compatible NVIDIA Windows host driver), `x86_64` WSL2 can exercise Linux Rust/UI/Python smoke checks and WSL2 CUDA driver visibility (`/usr/lib/wsl/lib/libcuda.so.1` + `nvidia-smi`), while `linux-x64-cuda` TripoSR inference remains **Experimental / unverified** until proven on bare-metal Ubuntu 22.04 x64 + physical NVIDIA hardware.
>   - On **Windows 11 ARM64 / Snapdragon** hosts (e.g., Snapdragon X Plus), WSL2 `Ubuntu-22.04` runs as **`aarch64` (`arm64`)**. **There is NO NVIDIA GPU, NO `/usr/lib/wsl/lib/libcuda.so.1`, and NO CUDA support or promise on Snapdragon.** `aarch64` WSL2 is **not** an x64 `.deb` build target and **not** an end-user platform; use it only for repeatable CPU/mocked/backend contract and protocol smoke checks.

---

## 1. Distro and WSL2 prerequisites

Verify from Windows PowerShell that `Ubuntu-22.04` is installed on WSL **version 2**:

```powershell
wsl -l -v
wsl --version
```

Inside WSL2 `Ubuntu-22.04`, verify the OS release and architecture:

```sh
cat /etc/os-release
uname -m
```

- Expected release: `ID=ubuntu`, `VERSION_ID="22.04"` (`Ubuntu 22.04.x LTS`). Other Linux distros or Ubuntu versions (e.g., 20.04, 24.04) are outside Sculpt's Linux baseline.
- If `apt-get` cannot locate `libwebkit2gtk-4.1-dev` or `libwebkit2gtk-4.1-0`, enable Ubuntu's `universe` repository first:

```sh
sudo add-apt-repository universe
sudo apt-get update
```

For full desktop shell builds on **`x86_64`** WSL2, install the same Tauri / WebKitGTK 4.1 prerequisites listed in [Ubuntu 22.04 desktop shell notes](linux-shell.md): `libwebkit2gtk-4.1-dev`, `build-essential`, `curl`, `wget`, `file`, `libxdo-dev`, `libssl-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `patchelf`, `xvfb`, Node.js 22+, and stable Rust (`x86_64-unknown-linux-gnu`).

---

## 2. Filesystem location: Linux `ext4` home vs `/mnt/c/` (DrvFS)

For building, installing Python venvs (`.sculpt-runtime`), running Cargo/Node/Vite, or testing library persistence, place your working checkout inside the native WSL2 **`ext4` Linux filesystem** (e.g. `~/sculpt`), **not** under `/mnt/c/...` (9p DrvFS):

```sh
mount | grep -E ' / | /mnt/c '
# /dev/sdd on / type ext4 (...)
# C:\ on /mnt/c type 9p (...,aname=drvfs;...)
```

Why Linux `ext4` vs `/mnt/c/` matters:

- **Build & I/O performance:** Cargo (`src-tauri/target`), `node_modules`, Vite bundling, and Python venv creation are substantially slower over the 9p `/mnt/c/` bridge.
- **POSIX permissions & symlinks:** `ext4` preserves POSIX executable bits (`chmod +x` on `venv/bin/python` and helper scripts), private `0600` file modes (`library.json`, `.library.lock`, `.library-*.tmp`), and symlinks reliably. Without an explicit WSL `/etc/wsl.conf` `metadata` mount option, default `/mnt/c/` DrvFS ignores `chmod 0600` (files remain `0777`) and can interfere with executable checks.
- **File locking & atomic writes:** Sculpt's library lock (`.library.lock` via `flock(LOCK_EX | LOCK_NB)`) and atomic manifest replacement (`fs::rename` + `fs::File::sync_all` on the file and parent directory) rely on POSIX filesystem semantics that behave natively on `ext4`. While `flock` synchronizes Linux processes inside WSL2, POSIX `flock` on `/mnt/c/` DrvFS is **not** shared with Windows host `LockFileEx` processes (do not open the same library directory concurrently from Windows and WSL2).
- **Line endings:** Shell scripts such as `scripts/verify-ubuntu-deb-install.sh` and `scripts/wsl2-smoke.sh` require LF (`\n`) line endings. Running across `/mnt/c/` with Windows CRLF checkout settings can break `bash` execution.
- **Read-only cross-mount smoke exception:** Lightweight pure-Python smoke checks (`PYTHONDONTWRITEBYTECODE=1`, writing scratch outputs only to `/tmp`) can safely inspect a checkout mounted at `/mnt/c/...` without modifying Windows host files.

---

## 3. WSLg display & WebKitGTK 4.1 (`DISPLAY`, `WAYLAND_DISPLAY`, `WEBKIT_DISABLE_DMABUF_RENDERER=1`)

Interactive WSL2 GUI sessions expose WSLg via:

- `DISPLAY` (XWayland, typically `:0`) and `/tmp/.X11-unix`
- `WAYLAND_DISPLAY` (typically `wayland-0`) and `$XDG_RUNTIME_DIR` (`/run/user/1000`, `/mnt/wslg`)

Two important WSL2 display rules:

1. **Always set `WEBKIT_DISABLE_DMABUF_RENDERER=1` for WebKitGTK 4.1 in WSL2 / WSLg / Xvfb:**
   WebKitGTK 4.1 (`2.42+`/`2.50+`) frequently renders a blank window or fails GBM/DMABUF buffer allocation under WSLg and headless Xvfb. Launch dev/installed shells with:

   ```sh
   WEBKIT_DISABLE_DMABUF_RENDERER=1 npm run desktop
   # or for an installed .deb binary on x86_64 WSL2:
   WEBKIT_DISABLE_DMABUF_RENDERER=1 sculpt
   ```

   If WSLg D3D12 Mesa exhibits WebGL or driver instability during shell smoke tests, `LIBGL_ALWAYS_SOFTWARE=1 WEBKIT_DISABLE_DMABUF_RENDERER=1` can be used as a developer-only diagnostic (never as a release recommendation).

2. **Non-interactive or headless shells (`DISPLAY` and `WAYLAND_DISPLAY` empty):**
   Commands invoked from Windows via `wsl -d Ubuntu-22.04 -- ...` or environments with `guiApplications=false` may have empty `DISPLAY` and `WAYLAND_DISPLAY`. Use `xvfb-run -a` (already handled automatically by `scripts/verify-ubuntu-deb-install.sh`) for headless UI/shell smoke tests, or install Playwright Chrome (`npx playwright install chrome --with-deps`) on `x86_64` WSL2.

---

## 4. Permissions

- Run Sculpt builds, `npm`, `cargo`, and `python3` tests as your standard non-root WSL2 user (e.g. `uid=1000`). Use `sudo` only for `apt-get` system packages or clean `.deb` install/remove smoke checks.
- Verify `/dev/dxg` (when present) has `crw-rw-rw-` permissions (`ls -la /dev/dxg`).
- On `ext4`, ensure `scripts/verify-ubuntu-deb-install.sh` and `scripts/wsl2-smoke.sh` retain executable/LF integrity and your `$XDG_DATA_HOME/com.sculpt.desktop/` (`~/.local/share/com.sculpt.desktop/`) directory is owned by your user (`library/`, `library-development/`, `logs/`, `runtime/`).
- `sudo apt-get remove -y sculpt` removes `/usr/bin/sculpt` while leaving `~/.local/share/com.sculpt.desktop/library/library.json` intact.

---

## 5. GPU passthrough & NVIDIA Windows host driver requirements

WSL2 does **not** expose bare-metal Linux GPU kernel modules or PCI DRM nodes:

- **WSL2 virtualization bridge:** WSL2 exposes `/dev/dxg` and `/usr/lib/wsl/lib/` (`libd3d12.so`, `libd3d12core.so`, `libdxcore.so`) from the Windows WDDM host instead of bare-metal `/dev/dri/card*` DRM sysfs entries or `/proc/driver/nvidia/version`.
- **NVIDIA CUDA on Windows x64 WSL2:**
  - Install a WSL2-compatible **NVIDIA Windows host driver** (Game Ready or Studio driver with WDDM 2.9+ / CUDA-on-WSL2 support) on **Windows**.
  - **Do NOT install Linux `nvidia-driver-*` kernel packages inside Ubuntu WSL2.** WSL2 injects `/usr/lib/wsl/lib/libcuda.so.1` and `nvidia-smi` from the Windows host driver automatically.
  - Sculpt's `src-tauri/src/harness/hardware/linux.rs` and `backend/setup_runtime.py::has_linux_cuda_driver()` probe `/usr/lib/wsl/lib/libcuda.so.1` and `nvidia-smi`.
- **Probe differences vs bare-metal Linux:**
  - Because `/sys/class/drm` and `/dev/dri` are typically absent in WSL2, if an NVIDIA GPU is absent or its Windows host driver is not installed/enabled, Sculpt reports `CUDA` as `unavailable` rather than `driver_missing`.
  - `/usr/share/vulkan/icd.d/` on Ubuntu 22.04 ships packaged Mesa ICD JSONs (including `lvp_icd.*.json` software lavapipe). Presence of ICD JSON files in `/usr/share/vulkan/icd.d/` does not imply hardware Vulkan GPU acceleration or TripoSR compatibility.
  - Even when `nvidia-smi` and `/usr/lib/wsl/lib/libcuda.so.1` work in `x86_64` WSL2, WSL2 CUDA checks remain **Developer/Beta** only and do **not** promote Ubuntu 22.04 x64 TripoSR from **Experimental / unverified** to **Supported**.

---

## 6. ARM64 / Snapdragon limitations (no CUDA promise)

On Windows 11 ARM64 / Snapdragon systems (such as Snapdragon X Plus):

- WSL2 `Ubuntu-22.04` runs as **`aarch64`** (`arm64`), not `x86_64`.
- Although `/dev/dxg` and `/usr/lib/wsl/lib/libd3d12.so` exist via WDDM, **there is NO NVIDIA GPU, NO `/usr/lib/wsl/lib/libcuda.so.1`, NO `nvidia-smi`, and NO CUDA support or promise on Snapdragon.**
- `aarch64` WSL2 is **not** an end-user platform and **not** a supported Linux `.deb` build target (`tauri.linux.conf.json` / CI targets `x86_64-unknown-linux-gnu` only).
- Sculpt enforces this boundary in code:
  - `backend/sculpt_backend/config.py::runtime_profile_name()` returns `"default"` (never `"linux-x64-cuda"`) for `aarch64` Python executables.
  - `backend/setup_runtime.py::verify_python_architecture()` explicitly rejects `arm64` ELF Python executables for `linux-x64-cuda`.
  - `src-tauri/src/harness/engines.rs` evaluates TripoSR as **`Unsupported`** on Linux `arm64` (even with `allow_experimental=true` or `allow_cpu_fallback=true`).

---

## 7. Repeatable WSL2 developer smoke checks

### A. Quick WSL2 environment & backend smoke check (works on both `x86_64` and `aarch64` WSL2)

Run the bundled smoke script inside `Ubuntu-22.04` (safe to run from either `~/sculpt` on `ext4` or read-only against `/mnt/c/...`; writes zero files into the repository):

```sh
bash scripts/wsl2-smoke.sh
```

What `scripts/wsl2-smoke.sh` checks:

1. Verifies Linux `Ubuntu 22.04` (`/etc/os-release`), reports `uname -m` (`x86_64` vs `aarch64`), root filesystem mount (`ext4` vs `9p` DrvFS warning), user UID/permissions, WSLg variables (`DISPLAY`, `WAYLAND_DISPLAY`, `XDG_RUNTIME_DIR`), `/dev/dxg`, `/usr/lib/wsl/lib/libcuda.so.1`, and `nvidia-smi`.
2. Syntax-checks `scripts/verify-ubuntu-deb-install.sh` (`bash -n`) and `scripts/wsl2-smoke.sh` (`bash -n`) and compiles all Python backend modules (`python3 -B` into a `/tmp` directory so no `__pycache__` is created).
3. Verifies ELF header inspection (`read_elf_machine`), `runtime_profile_name()`, `has_linux_cuda_driver()`, and strict `arm64` rejection for `linux-x64-cuda`.
4. Executes live `backend/worker.py` and recovery smoke checks in `/tmp` (`ext4`) without downloading weights or using CUDA:
   - Missing-runtime NDJSON `accepted` + `error` protocol sequence with zero `.glb` output, and `SCULPT_PARENT_PID=0` exit `130` parent-death guard.
   - Live parent-death watchdog (`start_parent_watchdog`) and POSIX process-group `killpg(SIGTERM)` cleanup of worker + descendant processes with zero orphans.
   - `stdout` vs `stderr` stream isolation (`print()` redirected to `stderr`, NDJSON-only `stdout`) using spaces and Unicode paths.
   - `atomic_write_bytes` atomic commit and interrupted `os.replace` rollback on `ext4` with zero leftover `.tmp` files.
   - POSIX `flock(LOCK_EX | LOCK_NB)` `.library.lock` (`0o600`) contention and `SIGKILL` crash lock recovery on `ext4`.
   - `validate_install` runtime corruption and repair detection.
5. If `pytest` is installed in the WSL2 environment, runs the non-ML contract test suite (`test_protocol.py`, `test_linux_runtime.py`, `test_worker.py`, `test_health.py`, `test_files.py`, `test_memory.py`).

### B. Full `x86_64` WSL2 shell, UI, and `.deb` smoke checks (on `x86_64` WSL2 inside `ext4` `~/sculpt`)

When developing on an **`x86_64`** Windows host in `~/sculpt` (Linux `ext4` home) with Node 22+, Rust (`x86_64-unknown-linux-gnu`), and WebKitGTK 4.1 prerequisites installed:

```sh
# 1. Static, frontend, and Rust checks
npm ci
npm run ci:hygiene
npm test
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo test --manifest-path src-tauri/Cargo.toml --target x86_64-unknown-linux-gnu --locked

# 2. UI smoke suite (uses WSLg or xvfb-run when headless)
npx playwright install chrome --with-deps
npm run test:ui

# 3. Interactive WSLg desktop shell smoke test
WEBKIT_DISABLE_DMABUF_RENDERER=1 npm run desktop

# 4. Candidate .deb build & local verification (does not replace clean VM/CI .deb testing)
npm run desktop:build -- --target x86_64-unknown-linux-gnu --bundles deb
npm run desktop:verify:linux-x64
```

### C. What remains outside WSL2 scope

- Clean-OS Ubuntu 22.04 x64 `.deb` install/launch/uninstall acceptance must still pass on a clean Ubuntu 22.04 x64 VM or `ubuntu-22.04` CI runner (`scripts/verify-ubuntu-deb-install.sh`).
- Live `linux-x64-cuda` TripoSR weight inference, cancellation, library persistence, and GLB/STL export acceptance require physical Ubuntu 22.04 x64 + NVIDIA GPU hardware.
