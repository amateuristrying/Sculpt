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
    backend_dir / "trellis2_worker.py",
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

    # --- v0.6.3 Linux/POSIX process-group, stdout/stderr, atomic save, flock recovery & repair smoke ---
    import fcntl
    import selectors
    import signal
    import time
    from sculpt_backend.config import SPEC, lockfile_for_profile
    from sculpt_backend.files import atomic_write_bytes
    from sculpt_backend.health import checksum, validate_install

    # 1. Parent-death watchdog kills worker session group + descendant (EOF on inherited pipe)
    child_code = """
import os, subprocess, sys, time
from worker import start_parent_watchdog
start_parent_watchdog()
subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(30)'])
print(os.getpid(), flush=True)
time.sleep(30)
"""
    parent_code = f"""
import os, subprocess, sys, time
subprocess.Popen([sys.executable, '-c', {child_code!r}],
                 start_new_session=True,
                 env={{**os.environ, 'SCULPT_PARENT_PID': str(os.getpid())}})
time.sleep(30)
"""
    parent_proc = subprocess.Popen(
        [sys.executable, "-c", parent_code],
        cwd=backend_dir,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    worker_pid = None
    try:
        with selectors.DefaultSelector() as sel:
            sel.register(parent_proc.stdout, selectors.EVENT_READ)
            assert sel.select(timeout=5), "Watchdog worker did not start"
        worker_pid = int(parent_proc.stdout.readline().strip())
        parent_proc.terminate()
        parent_proc.wait(timeout=5)
        out_p, err_p = parent_proc.communicate(timeout=5)
        assert out_p == "" and err_p == "", f"Unexpected output after parent death: {out_p!r} {err_p!r}"
    finally:
        if parent_proc.poll() is None:
            parent_proc.kill()
            parent_proc.wait(timeout=5)
        if worker_pid is not None:
            try:
                os.killpg(worker_pid, signal.SIGKILL)
            except ProcessLookupError:
                pass

    # 2. Explicit process-group SIGTERM cleans up descendant process without orphans
    desc_pid_file = td_path / "descendant.pid"
    pg_code = f"""
import subprocess, sys, time
from pathlib import Path
proc = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(30)'])
Path({str(desc_pid_file)!r}).write_text(str(proc.pid), encoding='utf-8')
print('READY', flush=True)
time.sleep(30)
"""
    leader = subprocess.Popen(
        [sys.executable, "-c", pg_code],
        start_new_session=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    desc_pid = None
    try:
        assert leader.stdout.readline().strip() == "READY"
        desc_pid = int(desc_pid_file.read_text(encoding="utf-8").strip())
        os.killpg(leader.pid, signal.SIGTERM)
        leader.wait(timeout=5)
        deadline = time.monotonic() + 2.0
        while time.monotonic() < deadline:
            try:
                os.kill(desc_pid, 0)
                time.sleep(0.05)
            except ProcessLookupError:
                break
        else:
            raise AssertionError(f"Descendant PID {desc_pid} survived killpg(SIGTERM)")
    finally:
        if leader.poll() is None:
            os.killpg(leader.pid, signal.SIGKILL)
            leader.wait(timeout=5)
        if desc_pid is not None:
            try:
                os.kill(desc_pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
    print("process_group_cleanup_smoke: ok (parent-death + killpg)")

    # 3. Worker stdout vs stderr isolation with spaces + Unicode paths
    unicode_dir = td_path / "sculpt — café workspace"
    unicode_dir.mkdir(parents=True, exist_ok=True)
    stub_pkg = td_path / "stub_mods" / "sculpt_backend"
    stub_pkg.mkdir(parents=True, exist_ok=True)
    (stub_pkg / "__init__.py").write_text(
        f"import pathlib\n__path__.append({str(backend_dir / 'sculpt_backend')!r})\n",
        encoding="utf-8",
    )
    (stub_pkg / "triposr.py").write_text(
        "def generate(req, root, emit):\n"
        "    print('STDERR_REDIRECT_CHECK')\n"
        "    emit('geometry', 50.0, 'WSL2 stubbed step')\n"
        "    out = __import__('pathlib').Path(req['outputPath'])\n"
        "    out.parent.mkdir(parents=True, exist_ok=True)\n"
        "    out.write_bytes(b'glTF\\x02\\x00\\x00\\x00\\x14\\x00\\x00\\x00')\n"
        "    return {'engine': 'triposr', 'faces': 1, 'vertices': 3}\n",
        encoding="utf-8",
    )
    rt_unicode = unicode_dir / "runtime"
    rt_files = {}
    for rel in [*SPEC["artifacts"], "TripoSR/tsr/system.py", "venv/bin/python"]:
        f = rt_unicode / rel
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_bytes(b"fixture")
        st = f.stat()
        rt_files[rel] = {"size": st.st_size, "modifiedNs": st.st_mtime_ns}
    default_lock = lockfile_for_profile("default")
    (rt_unicode / "ready.json").write_text(
        json.dumps(
            {
                "version": SPEC["version"],
                "engine": "triposr",
                "runtimeProfile": "default",
                "dependencyLockFile": default_lock.name,
                "dependencyLockSha256": checksum(default_lock),
                "modelRevision": SPEC["modelRevision"],
                "sourceRevision": SPEC["sourceRevision"],
                "files": rt_files,
            }
        ),
        encoding="utf-8",
    )
    out_glb = unicode_dir / "job out" / "mesh.glb"
    uni_req = unicode_dir / "request.json"
    uni_req.write_text(json.dumps({"jobId": "wsl2-uni-1", "outputPath": str(out_glb)}), encoding="utf-8")
    uni_res = subprocess.run(
        [
            sys.executable,
            "-c",
            (
                "import sys; "
                f"sys.path[:0] = [{str(td_path / 'stub_mods')!r}, {str(backend_dir)!r}]; "
                "import worker; "
                f"sys.argv = ['worker.py', '--request', {str(uni_req)!r}]; "
                "raise SystemExit(worker.main())"
            ),
        ],
        capture_output=True,
        text=True,
        env={
            **os.environ,
            "SCULPT_RUNTIME_DIR": str(rt_unicode),
            "SCULPT_RUNTIME_PROFILE": "default",
            "PYTHONDONTWRITEBYTECODE": "1",
        },
        timeout=10,
    )
    assert uni_res.returncode == 0, uni_res.stderr
    assert "STDERR_REDIRECT_CHECK" in uni_res.stderr
    assert "STDERR_REDIRECT_CHECK" not in uni_res.stdout
    uni_events = [json.loads(line) for line in uni_res.stdout.strip().splitlines() if line.strip()]
    assert [e["type"] for e in uni_events] == ["accepted", "progress", "result"]
    assert out_glb.is_file()
    print("worker_stdout_stderr_unicode_smoke: ok")

    # 4. Atomic save + interrupted write preservation on ext4
    atomic_target = unicode_dir / "atomic — café.glb"
    atomic_write_bytes(atomic_target, b"complete-v1")
    assert atomic_target.read_bytes() == b"complete-v1"
    orig_replace = os.replace
    try:
        def fail_replace(*_args):
            raise OSError("simulated interruption")
        os.replace = fail_replace
        try:
            atomic_write_bytes(atomic_target, b"partial-v2")
            raise AssertionError("Expected simulated replace failure")
        except OSError:
            pass
    finally:
        os.replace = orig_replace
    assert atomic_target.read_bytes() == b"complete-v1"
    assert not [p for p in unicode_dir.iterdir() if p.name.endswith(".tmp")]
    print("atomic_save_ext4_smoke: ok")

    # 5. POSIX flock .library.lock contention + SIGKILL lock recovery on ext4
    lock_path = unicode_dir / ".library.lock"
    holder_code = f"""
import fcntl, os, time
fd = os.open({str(lock_path)!r}, os.O_CREAT | os.O_RDWR, 0o600)
fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
print('LOCKED', flush=True)
time.sleep(30)
"""
    holder = subprocess.Popen(
        [sys.executable, "-c", holder_code],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    try:
        assert holder.stdout.readline().strip() == "LOCKED"
        if td_path.as_posix().startswith("/tmp"):
            assert (lock_path.stat().st_mode & 0o777) == 0o600
        fd2 = os.open(lock_path, os.O_RDWR)
        try:
            try:
                fcntl.flock(fd2, fcntl.LOCK_EX | fcntl.LOCK_NB)
                raise AssertionError("Second process unexpectedly acquired active flock")
            except BlockingIOError:
                pass
        finally:
            os.close(fd2)
        holder.kill()
        holder.wait(timeout=5)
        fd3 = os.open(lock_path, os.O_RDWR)
        try:
            fcntl.flock(fd3, fcntl.LOCK_EX | fcntl.LOCK_NB)
        finally:
            os.close(fd3)
    finally:
        if holder.poll() is None:
            holder.kill()
            holder.wait(timeout=5)
    print("posix_flock_recovery_smoke: ok")

    # 6. Runtime corruption/repair detection
    assert validate_install(rt_unicode)
    (rt_unicode / "models/triposr/model.ckpt").write_bytes(b"tampered")
    assert not validate_install(rt_unicode)
    print("runtime_repair_detection_smoke: ok")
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
