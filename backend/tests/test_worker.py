import json
import os
from pathlib import Path
import subprocess
import sys
import signal
import selectors

import pytest


WORKER = Path(__file__).resolve().parents[1] / "worker.py"


def test_missing_runtime_returns_protocol_error_and_no_asset(tmp_path):
    request = tmp_path / "request.json"
    request.write_text('{}')
    result = subprocess.run([sys.executable, str(WORKER), "--request", str(request)], capture_output=True, text=True,
                            env={**os.environ, "SCULPT_RUNTIME_DIR": str(tmp_path)}, timeout=10)
    assert result.returncode == 1
    events = [json.loads(line) for line in result.stdout.strip().splitlines() if line.strip()]
    assert events[0]["protocol"] == 1 and events[0]["type"] == "accepted"
    error_event = events[-1]
    assert error_event["protocol"] == 1 and error_event["type"] == "error"
    assert "not installed" in error_event["message"]
    assert not list(tmp_path.glob('*.glb'))


def test_worker_exits_if_desktop_died_before_interpreter_started(tmp_path):
    result = subprocess.run(
        [sys.executable, str(WORKER), '--request', str(tmp_path / 'missing.json')],
        capture_output=True, text=True, timeout=5,
        env={**os.environ, 'SCULPT_PARENT_PID': '0'},
    )
    assert result.returncode == 130
    # It must stop before runtime probing, imports or any reconstruction work.
    assert result.stdout == '' and result.stderr == ''


@pytest.mark.skipif(os.name != 'posix', reason='Desktop worker uses a POSIX process group')
def test_desktop_death_stops_worker_and_its_descendants():
    child_code = '''
import os, subprocess, sys, time
from worker import start_parent_watchdog
start_parent_watchdog()
subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(30)'])
print(os.getpid(), flush=True)
time.sleep(30)
'''
    parent_code = f'''
import os, subprocess, sys, time
subprocess.Popen([sys.executable, '-c', {child_code!r}],
                 start_new_session=True,
                 env={{**os.environ, 'SCULPT_PARENT_PID': str(os.getpid())}})
time.sleep(30)
'''
    # Both descendants inherit this pipe. EOF proves the watchdog terminates
    # the complete group, including a child that outlives its Python parent.
    parent = subprocess.Popen(
        [sys.executable, '-c', parent_code], cwd=WORKER.parent,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
    )
    worker_pid = None
    try:
        with selectors.DefaultSelector() as selector:
            selector.register(parent.stdout, selectors.EVENT_READ)
            assert selector.select(timeout=5), 'Worker did not start'
        worker_pid = int(parent.stdout.readline())
        parent.terminate()
        parent.wait(timeout=5)
        stdout, stderr = parent.communicate(timeout=5)
        assert stdout == '' and stderr == ''
    finally:
        if parent.poll() is None:
            parent.kill()
        parent.wait(timeout=5)
        if worker_pid is not None:
            try:
                os.killpg(worker_pid, signal.SIGKILL)
            except ProcessLookupError:
                pass


@pytest.mark.skipif(os.name != 'nt', reason='Windows Win32 OpenProcess parent watchdog test')
def test_windows_parent_death_stops_worker_watchdog(tmp_path):
    worker_log = tmp_path / "watchdog-exited.txt"
    worker_code = f"""
import os, sys, time
from pathlib import Path
from worker import start_parent_watchdog
start_parent_watchdog()
Path({str(worker_log)!r}).write_text("started", encoding="utf-8")
time.sleep(30)
"""
    parent_code = f"""
import os, subprocess, sys, time
proc = subprocess.Popen(
    [sys.executable, "-c", {worker_code!r}],
    cwd={str(WORKER.parent)!r},
    env={{**os.environ, "SCULPT_PARENT_PID": str(os.getpid())}},
)
print(proc.pid, flush=True)
time.sleep(30)
"""
    parent = subprocess.Popen(
        [sys.executable, "-c", parent_code],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    worker_pid = None
    try:
        line = parent.stdout.readline().strip()
        assert line.isdigit(), f"Unexpected parent output: {line!r}"
        worker_pid = int(line)
        deadline = __import__("time").monotonic() + 5.0
        while not worker_log.exists() and __import__("time").monotonic() < deadline:
            __import__("time").sleep(0.05)
        assert worker_log.exists(), "Worker watchdog did not start"

        parent.terminate()
        parent.wait(timeout=5)

        import ctypes
        synchronize = 0x00100000
        wait_object_0 = 0x00000000
        kernel32 = ctypes.windll.kernel32
        handle = kernel32.OpenProcess(synchronize, False, worker_pid)
        if handle:
            try:
                res = kernel32.WaitForSingleObject(handle, 5000)
                assert res == wait_object_0, f"Worker {worker_pid} remained alive after parent exit"
            finally:
                kernel32.CloseHandle(handle)
    finally:
        if parent.poll() is None:
            parent.kill()
            parent.wait(timeout=5)
        if worker_pid is not None:
            subprocess.run(["taskkill", "/F", "/PID", str(worker_pid)], capture_output=True)


def test_worker_redirects_library_stdout_to_stderr_and_handles_unicode_paths(tmp_path):
    """Library print() output goes to stderr while stdout remains strict NDJSON protocol."""
    import hashlib
    from sculpt_backend.config import SPEC, lockfile_for_profile, runtime_profile_name
    from sculpt_backend.health import checksum

    runtime_dir = tmp_path / "runtime — café"
    py_rel = "venv/Scripts/python.exe" if os.name == "nt" else "venv/bin/python"
    files = {}
    for rel in [*SPEC["artifacts"], "TripoSR/tsr/system.py", py_rel]:
        target = runtime_dir / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(b"fixture")
        st = target.stat()
        files[rel] = {"size": st.st_size, "modifiedNs": st.st_mtime_ns}

    profile = runtime_profile_name("default")
    lockfile = lockfile_for_profile(profile)
    manifest = {
        "version": SPEC["version"],
        "engine": "triposr",
        "runtimeProfile": profile,
        "dependencyLockFile": lockfile.name,
        "dependencyLockSha256": checksum(lockfile),
        "modelRevision": SPEC["modelRevision"],
        "sourceRevision": SPEC["sourceRevision"],
        "files": files,
    }
    (runtime_dir / "ready.json").write_text(json.dumps(manifest), encoding="utf-8")

    stub_pkg = tmp_path / "stub_mods" / "sculpt_backend"
    stub_pkg.mkdir(parents=True, exist_ok=True)
    # Minimal stub package that delegates everything except triposr so worker.py imports real modules
    (stub_pkg / "__init__.py").write_text(
        f"import pathlib\n__path__.append({str(WORKER.parent / 'sculpt_backend')!r})\n",
        encoding="utf-8",
    )
    (stub_pkg / "triposr.py").write_text(
        "def generate(req, root, emit):\n"
        "    print('NOISY_LIBRARY_STDOUT_REDIRECTED')\n"
        "    emit('geometry', 55.0, 'Stubbed step')\n"
        "    out = __import__('pathlib').Path(req['outputPath'])\n"
        "    out.parent.mkdir(parents=True, exist_ok=True)\n"
        "    out.write_bytes(b'glTF\\x02\\x00\\x00\\x00\\x14\\x00\\x00\\x00')\n"
        "    return {'engine': 'triposr', 'faces': 1, 'vertices': 3}\n",
        encoding="utf-8",
    )

    out_dir = tmp_path / "job — café output"
    out_glb = out_dir / "mesh.glb"
    req_file = out_dir / "request.json"
    out_dir.mkdir(parents=True, exist_ok=True)
    req_file.write_text(
        json.dumps(
            {
                "jobId": "job-unicode-1",
                "outputPath": str(out_glb),
                "sourceSha256": hashlib.sha256(b"img").hexdigest(),
            }
        ),
        encoding="utf-8",
    )

    env = {
        **os.environ,
        "SCULPT_RUNTIME_DIR": str(runtime_dir),
        "SCULPT_RUNTIME_PROFILE": profile,
        "PYTHONDONTWRITEBYTECODE": "1",
    }
    res = subprocess.run(
        [
            sys.executable,
            "-c",
            (
                "import sys; "
                f"sys.path[:0] = [{str(tmp_path / 'stub_mods')!r}, {str(WORKER.parent)!r}]; "
                "import worker; "
                f"sys.argv = ['worker.py', '--request', {str(req_file)!r}]; "
                "raise SystemExit(worker.main())"
            ),
        ],
        capture_output=True,
        text=True,
        env=env,
        timeout=10,
    )
    assert res.returncode == 0, res.stderr
    assert "NOISY_LIBRARY_STDOUT_REDIRECTED" in res.stderr
    assert "NOISY_LIBRARY_STDOUT_REDIRECTED" not in res.stdout
    events = [json.loads(line) for line in res.stdout.strip().splitlines() if line.strip()]
    assert [e["type"] for e in events] == ["accepted", "progress", "result"]
    assert events[-1]["artifacts"] == [str(out_glb)]
    assert out_glb.is_file()


@pytest.mark.skipif(os.name != "posix", reason="POSIX process-group kill test")
def test_posix_process_group_kill_cleans_up_descendants_without_orphans(tmp_path):
    pid_file = tmp_path / "descendant.pid"
    worker_code = f"""
import os, subprocess, sys, time
from pathlib import Path
proc = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(30)'])
Path({str(pid_file)!r}).write_text(str(proc.pid), encoding='utf-8')
print('READY', flush=True)
time.sleep(30)
"""
    leader = subprocess.Popen(
        [sys.executable, "-c", worker_code],
        start_new_session=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    descendant_pid = None
    try:
        line = leader.stdout.readline().strip()
        assert line == "READY", f"Unexpected output: {line!r}"
        descendant_pid = int(pid_file.read_text(encoding="utf-8").strip())

        os.killpg(leader.pid, signal.SIGTERM)
        leader.wait(timeout=5)

        deadline = __import__("time").monotonic() + 2.0
        while __import__("time").monotonic() < deadline:
            try:
                os.kill(descendant_pid, 0)
                __import__("time").sleep(0.05)
            except ProcessLookupError:
                break
        else:
            pytest.fail(f"Descendant PID {descendant_pid} survived process-group SIGTERM")
        assert not list(tmp_path.glob("*.glb"))
    finally:
        if leader.poll() is None:
            os.killpg(leader.pid, signal.SIGKILL)
            leader.wait(timeout=5)
        if descendant_pid is not None:
            try:
                os.kill(descendant_pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
