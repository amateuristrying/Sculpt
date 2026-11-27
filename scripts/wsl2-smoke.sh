#!/usr/bin/env bash
# Repeatable WSL2 Ubuntu 22.04 developer smoke check (environment, Python backend
# contracts, worker protocol, and optional pytest/toolchain checks).
# Runs safely on both x86_64 and aarch64 WSL2 without writing into the repository
# or requiring ML weights or CUDA. Does not imply bare-metal Ubuntu parity.
set -euo pipefail

if [[ "$(uname -s)" != "Linux" ]]; then
  echo "wsl2-smoke.sh must run inside Linux / WSL2" >&2
  exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
ARCH="$(uname -m)"

if [[ -r /etc/os-release ]]; then
  # shellcheck disable=SC1091
  source /etc/os-release
else
  echo "Missing /etc/os-release" >&2
  exit 1
fi

echo "=== Sculpt WSL2 Ubuntu Developer Smoke Check ==="
echo "OS: ${PRETTY_NAME:-unknown} (id=${ID:-unknown}, version=${VERSION_ID:-unknown})"
echo "Arch: $ARCH"
echo "User: $(id -un) (uid=$(id -u), gid=$(id -g))"

if [[ "${ID:-}" != "ubuntu" || "${VERSION_ID:-}" != "22.04" ]]; then
  echo "Expected Ubuntu 22.04 WSL2 distro, found ${PRETTY_NAME:-unknown}" >&2
  exit 1
fi

if [[ -r /proc/version ]] && grep -qiE "microsoft|wsl" /proc/version; then
  echo "Kernel: WSL2 detected ($(cut -d' ' -f1-3 /proc/version))"
else
  echo "Kernel: non-WSL Linux detected ($(uname -r)) — continuing smoke checks"
fi

REPO_FS_TYPE="$(df -T "$REPO_ROOT" | awk 'NR==2 {print $2}')"
echo "Repo path: $REPO_ROOT (filesystem=$REPO_FS_TYPE)"
if [[ "$REPO_FS_TYPE" == "9p" || "$REPO_ROOT" == /mnt/* ]]; then
  echo "NOTE: Repo is on Windows host mount ($REPO_FS_TYPE). Prefer Linux ext4 (e.g. ~/sculpt) for Rust/Node/venv builds and library lock tests."
fi

echo "WSLg env: DISPLAY=${DISPLAY:-<unset>} WAYLAND_DISPLAY=${WAYLAND_DISPLAY:-<unset>} XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-<unset>}"
echo "WebKitGTK tip: launch desktop shell with WEBKIT_DISABLE_DMABUF_RENDERER=1"

if [[ -e /dev/dxg ]]; then
  echo "GPU bridge: /dev/dxg present ($(stat -c '%A' /dev/dxg))"
else
  echo "GPU bridge: /dev/dxg absent"
fi

if [[ -f /usr/lib/wsl/lib/libcuda.so.1 ]]; then
  echo "WSL2 CUDA library: /usr/lib/wsl/lib/libcuda.so.1 present"
else
  echo "WSL2 CUDA library: /usr/lib/wsl/lib/libcuda.so.1 absent"
fi

if command -v nvidia-smi >/dev/null 2>&1; then
  echo "nvidia-smi: $(command -v nvidia-smi)"
else
  echo "nvidia-smi: not found"
fi

if [[ "$ARCH" == "aarch64" ]]; then
  echo "ARM64/Snapdragon note: aarch64 WSL2 has no NVIDIA CUDA support and is not an x64 .deb or end-user target."
fi

echo "--- Checking LF shell scripts ---"
bash -n "$REPO_ROOT/scripts/verify-ubuntu-deb-install.sh"
bash -n "$REPO_ROOT/scripts/wsl2-smoke.sh"

echo "--- Running pure-Python backend syntax, ELF/ABI, and worker protocol smoke checks ---"
PYTHONDONTWRITEBYTECODE=1 PYTHONPATH="$REPO_ROOT/backend" python3 -B - "$REPO_ROOT" <<'PYEOF'
import json
import os
import pathlib
import py_compile
import subprocess
import sys
import tempfile

repo_root = pathlib.Path(sys.argv[1])
backend_dir = repo_root / "backend"

py_files = [
    backend_dir / "setup_runtime.py",
    backend_dir / "download_models.py",
    backend_dir / "worker.py",
    *sorted((backend_dir / "sculpt_backend").glob("*.py")),
]

with tempfile.TemporaryDirectory(prefix="sculpt-wsl2-smoke-") as td:
    td_path = pathlib.Path(td)
    for src in py_files:
        py_compile.compile(str(src), cfile=str(td_path / f"{src.name}c"), doraise=True)
    print(f"py_compile: ok ({len(py_files)} files)")

    import setup_runtime
    from sculpt_backend.config import python_platform_info, read_elf_machine, runtime_profile_name
    from sculpt_backend.protocol import emit_accepted, parse_envelope

    elf_arch = read_elf_machine(pathlib.Path(sys.executable))
    plat = python_platform_info(pathlib.Path(sys.executable))
    profile = runtime_profile_name()
    cuda_drv = setup_runtime.has_linux_cuda_driver()
    print(f"python_elf={elf_arch} platform={plat['pythonPlatform']} profile={profile} has_linux_cuda_driver={cuda_drv}")

    if elf_arch == "arm64":
        assert profile == "default", f"Expected arm64 profile 'default', got {profile}"
        try:
            setup_runtime.verify_python_architecture(pathlib.Path(sys.executable), "linux-x64-cuda")
            raise AssertionError("Expected linux-x64-cuda to reject arm64 ELF Python")
        except ValueError as exc:
            print(f"arm64_cuda_rejection: ok ({exc})")

    # Protocol round-trip
    import io
    buf = io.StringIO()
    emit_accepted(job_id="wsl2-smoke", message="WSL2 smoke check", stream=buf)
    parsed = parse_envelope(buf.getvalue())
    assert parsed["protocol"] == 1 and parsed["type"] == "accepted"

    # Worker missing-runtime & parent-death contract smoke
    req = td_path / "request.json"
    req.write_text("{}", encoding="utf-8")
    missing_env = {**os.environ, "SCULPT_RUNTIME_DIR": str(td_path), "PYTHONDONTWRITEBYTECODE": "1"}
    res = subprocess.run(
        [sys.executable, str(backend_dir / "worker.py"), "--request", str(req)],
        capture_output=True,
        text=True,
        env=missing_env,
        timeout=10,
    )
    assert res.returncode == 1, f"Expected exit 1 for missing runtime, got {res.returncode}"
    events = [json.loads(line) for line in res.stdout.strip().splitlines() if line.strip()]
    assert len(events) >= 2 and events[0]["type"] == "accepted" and events[-1]["type"] == "error"
    assert not list(td_path.glob("*.glb"))

    dead_env = {**os.environ, "SCULPT_PARENT_PID": "0", "PYTHONDONTWRITEBYTECODE": "1"}
    dead_res = subprocess.run(
        [sys.executable, str(backend_dir / "worker.py"), "--request", str(req)],
        capture_output=True,
        text=True,
        env=dead_env,
        timeout=5,
    )
    assert dead_res.returncode == 130, f"Expected exit 130 when parent PID is dead, got {dead_res.returncode}"
    print("worker_protocol_smoke: ok (missing-runtime + parent-death)")
PYEOF

if python3 -m pytest --version >/dev/null 2>&1; then
  echo "--- Running pytest backend contract tests ---"
  PYTHONDONTWRITEBYTECODE=1 PYTHONPATH="$REPO_ROOT/backend" python3 -B -m pytest \
    "$REPO_ROOT/backend/tests/test_protocol.py" \
    "$REPO_ROOT/backend/tests/test_linux_runtime.py" \
    "$REPO_ROOT/backend/tests/test_worker.py" \
    "$REPO_ROOT/backend/tests/test_health.py" \
    "$REPO_ROOT/backend/tests/test_files.py" \
    "$REPO_ROOT/backend/tests/test_memory.py" \
    -q -o cache_dir=/tmp/sculpt-pytest-cache
else
  echo "pytest: not installed in this WSL2 Python environment (optional; pure-Python smoke checks passed)"
fi

echo "WSL2 Ubuntu 22.04 developer smoke check passed."
