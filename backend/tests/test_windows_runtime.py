import importlib
import json
import os
from pathlib import Path
import struct
import sys
import types

import pytest

import setup_runtime
from sculpt_backend.config import (
    LOCKFILES,
    SPEC,
    lockfile_for_profile,
    read_pe_machine,
    runtime_profile_name,
)
from sculpt_backend.health import checksum, validate_install, write_verified_manifest
from sculpt_backend.memory import peak_process_memory_mb


def _make_pe_header(machine: int) -> bytes:
    buf = bytearray(128)
    buf[0:2] = b"MZ"
    struct.pack_into("<I", buf, 0x3C, 0x40)
    buf[0x40:0x44] = b"PE\x00\x00"
    struct.pack_into("<H", buf, 0x44, machine)
    return bytes(buf)


def test_windows_cuda_lockfile_pins_cuda_torch_and_windows_markers():
    lockfile = lockfile_for_profile("windows-x64-cuda")
    assert lockfile.name == "requirements.windows-cuda.lock"
    text = lockfile.read_text()
    assert "--torch-backend cu126" in text
    assert "torch==2.8.0+cu126" in text
    assert "onnxruntime==1.22.1" in text
    assert "xatlas==0.0.11" in text
    assert "fast-simplification==0.2.0" in text
    assert "colorama==0.4.6" in text
    assert "pyreadline3==3.5.6" in text
    assert text.count("--hash=sha256:") > 50


def test_runtime_profile_and_install_plan_selection():
    assert runtime_profile_name("windows-x64-cuda") == "windows-x64-cuda"
    assert runtime_profile_name("macos-arm64") == "macos-arm64"
    assert set(LOCKFILES) >= {"default", "macos-arm64", "windows-x64-cuda"}
    plan = setup_runtime.install_plan_for_profile("windows-x64-cuda")
    assert plan["profile"] == "windows-x64-cuda"
    assert plan["lockfile"].name == "requirements.windows-cuda.lock"
    assert plan["uvInstallArgs"] == ["--torch-backend", "cu126"]
    with pytest.raises(ValueError, match="Unsupported runtime profile"):
        runtime_profile_name("windows-arm64-fake")


def test_pe_machine_header_inspection(tmp_path):
    x64_bin = tmp_path / "python-x64.exe"
    arm_bin = tmp_path / "python-arm64.exe"
    x86_bin = tmp_path / "python-x86.exe"
    bad_bin = tmp_path / "not-pe.bin"
    x64_bin.write_bytes(_make_pe_header(0x8664))
    arm_bin.write_bytes(_make_pe_header(0xAA64))
    x86_bin.write_bytes(_make_pe_header(0x014C))
    bad_bin.write_bytes(b"\x7fELF" + b"\x00" * 64)

    assert read_pe_machine(x64_bin) == "x86_64"
    assert read_pe_machine(arm_bin) == "arm64"
    assert read_pe_machine(x86_bin) == "x86"
    assert read_pe_machine(bad_bin) is None

    if os.name == "nt":
        assert read_pe_machine(Path(sys.executable)) in {"x86_64", "arm64"}


def test_setup_watchdog_never_calls_os_kill_on_windows(monkeypatch):
    monkeypatch.setattr(setup_runtime.os, "name", "nt")
    monkeypatch.setattr(setup_runtime.os, "getppid", lambda: 4242)

    def fail_kill(*_args, **_kwargs):
        raise AssertionError("os.kill must never be called on Windows")

    monkeypatch.setattr(setup_runtime.os, "kill", fail_kill)
    assert setup_runtime._is_parent_alive(0) is False
    assert setup_runtime._is_parent_alive(9999) is False


def test_peak_process_memory_mb_is_portable():
    peak = peak_process_memory_mb()
    assert isinstance(peak, float)
    assert peak > 0.0


def test_windows_cuda_manifest_validation_and_rejection(tmp_path):
    lockfile = lockfile_for_profile("windows-x64-cuda")
    files = {}
    for name in [*SPEC["artifacts"], "TripoSR/tsr/system.py", "venv/Scripts/python.exe"]:
        path = tmp_path / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"windows runtime fixture")
        stat = path.stat()
        files[name] = {"size": stat.st_size, "modifiedNs": stat.st_mtime_ns}

    manifest = {
        "version": SPEC["version"],
        "engine": "triposr",
        "runtimeProfile": "windows-x64-cuda",
        "dependencyLockFile": "requirements.windows-cuda.lock",
        "dependencyLockSha256": checksum(lockfile),
        "modelRevision": SPEC["modelRevision"],
        "sourceRevision": SPEC["sourceRevision"],
        "torchVersion": "2.8.0+cu126",
        "mpsAvailable": False,
        "cudaAvailable": True,
        "cudaVersion": "12.6",
        "cudaDeviceName": "NVIDIA GeForce RTX 4080",
        "pythonPlatform": "win-amd64",
        "pythonArchitecture": "x86_64",
        "files": files,
    }
    (tmp_path / "ready.json").write_text(json.dumps(manifest))
    assert validate_install(tmp_path)

    # Wrong Python architecture must fail Windows x64 CUDA validation
    bad_arch = {**manifest, "pythonArchitecture": "arm64"}
    (tmp_path / "ready.json").write_text(json.dumps(bad_arch))
    assert not validate_install(tmp_path)

    # Disallowed lockfile path must fail validation
    bad_lock = {**manifest, "dependencyLockFile": "../requirements.lock"}
    (tmp_path / "ready.json").write_text(json.dumps(bad_lock))
    assert not validate_install(tmp_path)

    # POSIX python path must fail for windows-x64-cuda profile
    posix_files = {k: v for k, v in files.items() if k != "venv/Scripts/python.exe"}
    posix_py = tmp_path / "venv/bin/python"
    posix_py.parent.mkdir(parents=True, exist_ok=True)
    posix_py.write_bytes(b"posix")
    st = posix_py.stat()
    posix_files["venv/bin/python"] = {"size": st.st_size, "modifiedNs": st.st_mtime_ns}
    bad_py = {**manifest, "files": posix_files}
    (tmp_path / "ready.json").write_text(json.dumps(bad_py))
    assert not validate_install(tmp_path)


def test_write_verified_manifest_records_windows_cuda_provenance(tmp_path, monkeypatch):
    for rel, expected_sha in SPEC["artifacts"].items():
        target = tmp_path / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        # Monkeypatch checksum instead of forging SHA-256 bytes.
        target.write_bytes(b"artifact")

    py_rel = "venv/Scripts/python.exe" if os.name == "nt" else "venv/bin/python"
    py_path = tmp_path / py_rel
    py_path.parent.mkdir(parents=True, exist_ok=True)
    py_path.write_bytes(_make_pe_header(0x8664))

    tsr_file = tmp_path / "TripoSR/tsr/system.py"
    tsr_file.parent.mkdir(parents=True, exist_ok=True)
    tsr_file.write_text("# stub")

    site_pkg = tmp_path / "venv/Lib/site-packages"
    site_pkg.mkdir(parents=True, exist_ok=True)
    fake_modules = {}
    for mod_name in ("torch", "psutil", "rembg", "skimage", "xatlas", "fast_simplification"):
        mod_file = site_pkg / f"{mod_name}.py"
        mod_file.write_text("# mod")
        mod = types.ModuleType(mod_name)
        mod.__file__ = str(mod_file)
        fake_modules[mod_name] = mod

    fake_modules["torch"].__version__ = "2.8.0+cu126"
    fake_modules["torch"].backends = types.SimpleNamespace(
        mps=types.SimpleNamespace(is_available=lambda: False)
    )
    fake_modules["torch"].version = types.SimpleNamespace(cuda="12.6")
    fake_modules["torch"].cuda = types.SimpleNamespace(
        is_available=lambda: True,
        get_device_name=lambda _idx=0: "NVIDIA GeForce RTX 4080",
    )

    for name, mod in fake_modules.items():
        monkeypatch.setitem(sys.modules, name, mod)

    lock_sha = checksum(lockfile_for_profile("windows-x64-cuda"))
    monkeypatch.setattr(
        "sculpt_backend.health.checksum",
        lambda p: SPEC["artifacts"].get(Path(p).relative_to(tmp_path).as_posix(), lock_sha)
        if Path(p).is_relative_to(tmp_path)
        else checksum(p),
    )

    write_verified_manifest(tmp_path, runtime_profile="windows-x64-cuda")
    manifest = json.loads((tmp_path / "ready.json").read_text())
    assert manifest["runtimeProfile"] == "windows-x64-cuda"
    assert manifest["dependencyLockFile"] == "requirements.windows-cuda.lock"
    assert manifest["cudaAvailable"] is True
    assert manifest["mpsAvailable"] is False
    assert manifest["cudaVersion"] == "12.6"
    assert manifest["cudaDeviceName"] == "NVIDIA GeForce RTX 4080"
    assert manifest["torchVersion"] == "2.8.0+cu126"
    if os.name == "nt":
        assert manifest["pythonArchitecture"] == "x86_64"


def test_triposr_cuda_refuses_unavailable_cuda_without_cpu_fallback(tmp_path, monkeypatch):
    triposr = importlib.import_module("sculpt_backend.triposr")
    source = tmp_path / "source.png"
    source.write_bytes(b"fake-image")

    fake_torch = types.ModuleType("torch")
    fake_torch.backends = types.SimpleNamespace(mps=types.SimpleNamespace(is_available=lambda: False))
    fake_torch.cuda = types.SimpleNamespace(is_available=lambda: False)
    monkeypatch.setitem(sys.modules, "torch", fake_torch)
    monkeypatch.setitem(sys.modules, "numpy", types.ModuleType("numpy"))

    for mod_name in (
        "sculpt_backend.images",
        "sculpt_backend.memory",
        "sculpt_backend.refinement",
        "sculpt_backend.scene_cache",
    ):
        if mod_name == "sculpt_backend.images":
            m = types.ModuleType(mod_name)
            m.prepare_image = lambda *_a, **_kw: None
            monkeypatch.setitem(sys.modules, mod_name, m)
        elif mod_name == "sculpt_backend.refinement":
            m = types.ModuleType(mod_name)
            m.clean_mesh = lambda mesh, _s: (mesh, {})
            m.refinement_settings = lambda *_a, **_kw: {"resolution": 96, "densityThreshold": 25.0, "removeSmallComponents": False, "smoothingIterations": 0, "textureResolution": "vertex", "targetFaceCount": None}
            m.check_refinement_memory = lambda *_a, **_kw: None
            monkeypatch.setitem(sys.modules, mod_name, m)
        elif mod_name == "sculpt_backend.scene_cache":
            m = types.ModuleType(mod_name)
            m.CACHE_FILENAME = "scene-cache.npz"
            m.read_scene_cache = lambda *_a, **_kw: (None, None)
            m.write_scene_cache = lambda *_a, **_kw: None
            m.validate_source_hash = lambda h: h
            monkeypatch.setitem(sys.modules, mod_name, m)

    with pytest.raises(ValueError, match="PyTorch CUDA backend is unavailable"):
        triposr.generate(
            {
                "sourcePath": str(source),
                "outputPath": str(tmp_path / "out" / "mesh.glb"),
                "quality": "draft",
                "device": "cuda",
            },
            tmp_path,
            lambda *_a: None,
        )


def test_triposr_auto_never_falls_back_to_cpu_and_explicit_cpu_requires_confirmation(tmp_path, monkeypatch):
    triposr = importlib.import_module("sculpt_backend.triposr")
    source = tmp_path / "source.png"
    source.write_bytes(b"fake-image")

    fake_torch = types.ModuleType("torch")
    fake_torch.backends = types.SimpleNamespace(mps=types.SimpleNamespace(is_available=lambda: False))
    fake_torch.cuda = types.SimpleNamespace(is_available=lambda: False)
    monkeypatch.setitem(sys.modules, "torch", fake_torch)
    monkeypatch.setitem(sys.modules, "numpy", types.ModuleType("numpy"))

    images_mod = types.ModuleType("sculpt_backend.images")
    images_mod.prepare_image = lambda *_a, **_kw: None
    monkeypatch.setitem(sys.modules, "sculpt_backend.images", images_mod)

    ref_mod = types.ModuleType("sculpt_backend.refinement")
    ref_mod.clean_mesh = lambda mesh, _s: (mesh, {})
    ref_mod.refinement_settings = lambda *_a, **_kw: {"resolution": 96, "densityThreshold": 25.0, "removeSmallComponents": False, "smoothingIterations": 0, "textureResolution": "vertex", "targetFaceCount": None}
    ref_mod.check_refinement_memory = lambda *_a, **_kw: None
    monkeypatch.setitem(sys.modules, "sculpt_backend.refinement", ref_mod)

    cache_mod = types.ModuleType("sculpt_backend.scene_cache")
    cache_mod.CACHE_FILENAME = "scene-cache.npz"
    cache_mod.read_scene_cache = lambda *_a, **_kw: (None, None)
    cache_mod.write_scene_cache = lambda *_a, **_kw: None
    cache_mod.validate_source_hash = lambda h: h
    monkeypatch.setitem(sys.modules, "sculpt_backend.scene_cache", cache_mod)

    # device="auto" when neither MPS nor CUDA is available must NEVER fall back to CPU
    with pytest.raises(ValueError, match="refusing silent CPU fallback"):
        triposr.generate(
            {
                "sourcePath": str(source),
                "outputPath": str(tmp_path / "out" / "mesh.glb"),
                "quality": "draft",
                "device": "auto",
            },
            tmp_path,
            lambda *_a: None,
        )

    # device="cpu" with requireExplicitCpuConfirmation=True must reject without allowCpuFallback=True
    with pytest.raises(ValueError, match="explicit user confirmation"):
        triposr.generate(
            {
                "sourcePath": str(source),
                "outputPath": str(tmp_path / "out" / "mesh.glb"),
                "quality": "draft",
                "device": "cpu",
                "requireExplicitCpuConfirmation": True,
                "allowCpuFallback": False,
            },
            tmp_path,
            lambda *_a: None,
        )


def test_is_parent_alive_tracks_live_and_exited_ancestor_process():
    import subprocess
    from sculpt_backend.config import is_parent_alive

    proc = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(10)"])
    try:
        assert is_parent_alive(proc.pid) is True
    finally:
        proc.terminate()
        proc.wait(timeout=5)
    assert is_parent_alive(proc.pid) is False
