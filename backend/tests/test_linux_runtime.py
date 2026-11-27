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
    python_platform_info,
    read_elf_machine,
    runtime_profile_name,
)
from sculpt_backend.health import checksum, validate_install, write_verified_manifest


def _make_elf_header(machine: int, *, elf_class: int = 2, endian: int = 1) -> bytes:
    buf = bytearray(64)
    buf[0:4] = b"\x7fELF"
    buf[4] = elf_class
    buf[5] = endian
    buf[6] = 1
    fmt = "<H" if endian == 1 else ">H"
    struct.pack_into(fmt, buf, 16, 3)  # ET_DYN
    struct.pack_into(fmt, buf, 18, machine)
    return bytes(buf)


def test_linux_cuda_lockfile_pins_cuda_torch_and_nvidia_packages():
    lockfile = lockfile_for_profile("linux-x64-cuda")
    assert lockfile.name == "requirements.linux-cuda.lock"
    text = lockfile.read_text()
    assert "--torch-backend cu126" in text
    assert "torch==2.8.0+cu126" in text
    assert "nvidia-cublas-cu12==" in text
    assert "nvidia-cuda-runtime-cu12==" in text
    assert "nvidia-cudnn-cu12==" in text
    assert "triton==3.4.0" in text
    assert "onnxruntime==1.22.1" in text
    assert "psutil==7.0.0" in text
    assert "xatlas==0.0.11" in text
    assert "fast-simplification==0.2.0" in text
    assert text.count("--hash=sha256:") > 50


def test_linux_runtime_profile_and_install_plan_selection(tmp_path, monkeypatch):
    assert runtime_profile_name("linux-x64-cuda") == "linux-x64-cuda"
    assert LOCKFILES["linux-x64-cuda"] == "requirements.linux-cuda.lock"
    plan = setup_runtime.install_plan_for_profile("linux-x64-cuda")
    assert plan["profile"] == "linux-x64-cuda"
    assert plan["lockfile"].name == "requirements.linux-cuda.lock"
    assert plan["uvInstallArgs"] == ["--torch-backend", "cu126"]

    x64_py = tmp_path / "python-x64"
    arm64_py = tmp_path / "python-arm64"
    x64_py.write_bytes(_make_elf_header(0x3E))
    arm64_py.write_bytes(_make_elf_header(0xB7))

    monkeypatch.delenv("SCULPT_RUNTIME_PROFILE", raising=False)
    monkeypatch.setattr("sculpt_backend.config.os.name", "posix")
    monkeypatch.setattr("sculpt_backend.config.sys.platform", "linux")
    monkeypatch.setattr("sculpt_backend.config.sys.executable", str(x64_py))
    assert runtime_profile_name() == "linux-x64-cuda"

    monkeypatch.setattr("sculpt_backend.config.sys.executable", str(arm64_py))
    assert runtime_profile_name() == "default"


def test_elf_machine_header_inspection(tmp_path):
    x64_bin = tmp_path / "python-x64"
    arm_bin = tmp_path / "python-arm64"
    x86_bin = tmp_path / "python-x86"
    pe_bin = tmp_path / "python.exe"
    x64_bin.write_bytes(_make_elf_header(0x3E))
    arm_bin.write_bytes(_make_elf_header(0xB7))
    x86_bin.write_bytes(_make_elf_header(0x03, elf_class=1))
    pe_bin.write_bytes(b"MZ" + b"\x00" * 64)

    assert read_elf_machine(x64_bin) == "x86_64"
    assert read_elf_machine(arm_bin) == "arm64"
    assert read_elf_machine(x86_bin) == "x86"
    assert read_elf_machine(pe_bin) is None


def test_verify_python_architecture_enforces_linux_x64_elf_and_platform(tmp_path, monkeypatch):
    arm_py = tmp_path / "venv/bin/python-arm64"
    arm_py.parent.mkdir(parents=True, exist_ok=True)
    arm_py.write_bytes(_make_elf_header(0xB7))
    with pytest.raises(ValueError, match="x86_64 ELF Python"):
        setup_runtime.verify_python_architecture(arm_py, "linux-x64-cuda")

    x64_py = tmp_path / "venv/bin/python"
    x64_py.write_bytes(_make_elf_header(0x3E))

    monkeypatch.setattr(
        setup_runtime.subprocess,
        "run",
        lambda *_a, **_kw: types.SimpleNamespace(
            stdout=json.dumps({"major": 3, "minor": 11, "bits": 64, "platform": "linux-aarch64"})
        ),
    )
    with pytest.raises(ValueError, match="linux-x86_64 Python"):
        setup_runtime.verify_python_architecture(x64_py, "linux-x64-cuda")

    monkeypatch.setattr(
        setup_runtime.subprocess,
        "run",
        lambda *_a, **_kw: types.SimpleNamespace(
            stdout=json.dumps({"major": 3, "minor": 11, "bits": 64, "platform": "linux-x86_64"})
        ),
    )
    info = setup_runtime.verify_python_architecture(x64_py, "linux-x64-cuda")
    assert info["platform"] == "linux-x86_64"
    assert info["bits"] == 64


def test_has_linux_cuda_driver_detection(monkeypatch):
    monkeypatch.setattr(setup_runtime.sys, "platform", "win32")
    assert setup_runtime.has_linux_cuda_driver() is False

    monkeypatch.setattr(setup_runtime.sys, "platform", "linux")
    monkeypatch.setattr(setup_runtime.Path, "is_file", lambda _self: False)
    monkeypatch.setattr(setup_runtime.shutil, "which", lambda _cmd: None)
    assert setup_runtime.has_linux_cuda_driver() is False

    monkeypatch.setattr(setup_runtime.shutil, "which", lambda cmd: "/usr/bin/nvidia-smi" if cmd == "nvidia-smi" else None)
    monkeypatch.setattr(
        setup_runtime.subprocess,
        "run",
        lambda *_a, **_kw: types.SimpleNamespace(returncode=0, stdout="NVIDIA GeForce RTX 4080\n"),
    )
    assert setup_runtime.has_linux_cuda_driver() is True

    # WSL2 x64 host-driver passthrough exposes /usr/lib/wsl/lib/libcuda.so.1
    monkeypatch.setattr(setup_runtime.shutil, "which", lambda _cmd: None)
    monkeypatch.setattr(
        setup_runtime.Path,
        "is_file",
        lambda self: self.as_posix() == "/usr/lib/wsl/lib/libcuda.so.1",
    )
    assert setup_runtime.has_linux_cuda_driver() is True


def test_wsl2_arm64_snapdragon_never_selects_linux_cuda_profile(tmp_path, monkeypatch):
    arm64_py = tmp_path / "python-wsl-arm64"
    arm64_py.write_bytes(_make_elf_header(0xB7))

    monkeypatch.delenv("SCULPT_RUNTIME_PROFILE", raising=False)
    monkeypatch.setattr("sculpt_backend.config.os.name", "posix")
    monkeypatch.setattr("sculpt_backend.config.sys.platform", "linux")
    monkeypatch.setattr("sculpt_backend.config.sys.executable", str(arm64_py))
    monkeypatch.setattr("sculpt_backend.config.platform.machine", lambda: "aarch64")
    monkeypatch.setattr("sculpt_backend.config.sysconfig.get_platform", lambda: "linux-aarch64")
    assert runtime_profile_name() == "default"

    with pytest.raises(ValueError, match="x86_64 ELF Python"):
        setup_runtime.verify_python_architecture(arm64_py, "linux-x64-cuda")


def test_linux_cuda_manifest_validation_and_rejection(tmp_path):
    lockfile = lockfile_for_profile("linux-x64-cuda")
    files = {}
    for name in [*SPEC["artifacts"], "TripoSR/tsr/system.py", "venv/bin/python"]:
        path = tmp_path / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(_make_elf_header(0x3E) if name == "venv/bin/python" else b"linux runtime fixture")
        stat = path.stat()
        files[name] = {"size": stat.st_size, "modifiedNs": stat.st_mtime_ns}

    manifest = {
        "version": SPEC["version"],
        "engine": "triposr",
        "runtimeProfile": "linux-x64-cuda",
        "dependencyLockFile": "requirements.linux-cuda.lock",
        "dependencyLockSha256": checksum(lockfile),
        "modelRevision": SPEC["modelRevision"],
        "sourceRevision": SPEC["sourceRevision"],
        "torchVersion": "2.8.0+cu126",
        "mpsAvailable": False,
        "cudaAvailable": True,
        "cudaVersion": "12.6",
        "cudaDeviceName": "NVIDIA GeForce RTX 4080",
        "pythonPlatform": "linux-x86_64",
        "pythonArchitecture": "x86_64",
        "files": files,
    }
    (tmp_path / "ready.json").write_text(json.dumps(manifest))
    assert validate_install(tmp_path)

    # Wrong Python architecture must fail Linux x64 CUDA validation
    (tmp_path / "ready.json").write_text(json.dumps({**manifest, "pythonArchitecture": "arm64"}))
    assert not validate_install(tmp_path)

    # Wrong Python platform must fail Linux x64 CUDA validation
    (tmp_path / "ready.json").write_text(json.dumps({**manifest, "pythonPlatform": "linux-aarch64"}))
    assert not validate_install(tmp_path)

    # macOS lockfile must fail Linux x64 CUDA validation
    macos_lock = lockfile_for_profile("macos-arm64")
    (tmp_path / "ready.json").write_text(
        json.dumps(
            {
                **manifest,
                "dependencyLockFile": "requirements.lock",
                "dependencyLockSha256": checksum(macos_lock),
            }
        )
    )
    assert not validate_install(tmp_path)

    # Windows python path must fail for linux-x64-cuda profile
    win_files = {k: v for k, v in files.items() if k != "venv/bin/python"}
    win_py = tmp_path / "venv/Scripts/python.exe"
    win_py.parent.mkdir(parents=True, exist_ok=True)
    win_py.write_bytes(b"win")
    st = win_py.stat()
    win_files["venv/Scripts/python.exe"] = {"size": st.st_size, "modifiedNs": st.st_mtime_ns}
    (tmp_path / "ready.json").write_text(json.dumps({**manifest, "files": win_files}))
    assert not validate_install(tmp_path)


def test_write_verified_manifest_records_linux_cuda_provenance(tmp_path, monkeypatch):
    for rel in SPEC["artifacts"]:
        target = tmp_path / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(b"artifact")

    py_path = tmp_path / "venv/bin/python"
    py_path.parent.mkdir(parents=True, exist_ok=True)
    py_path.write_bytes(_make_elf_header(0x3E))
    monkeypatch.setattr("sculpt_backend.health.find_venv_python_key", lambda _root: "venv/bin/python")
    monkeypatch.setattr(
        "sculpt_backend.config.sysconfig.get_platform",
        lambda: "linux-x86_64",
    )

    tsr_file = tmp_path / "TripoSR/tsr/system.py"
    tsr_file.parent.mkdir(parents=True, exist_ok=True)
    tsr_file.write_text("# stub")

    site_pkg = tmp_path / "venv/lib/python3.11/site-packages"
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

    lock_sha = checksum(lockfile_for_profile("linux-x64-cuda"))
    monkeypatch.setattr(
        "sculpt_backend.health.checksum",
        lambda p: SPEC["artifacts"].get(Path(p).relative_to(tmp_path).as_posix(), lock_sha)
        if Path(p).is_relative_to(tmp_path)
        else checksum(p),
    )

    write_verified_manifest(tmp_path, runtime_profile="linux-x64-cuda")
    manifest = json.loads((tmp_path / "ready.json").read_text())
    assert manifest["runtimeProfile"] == "linux-x64-cuda"
    assert manifest["dependencyLockFile"] == "requirements.linux-cuda.lock"
    assert manifest["cudaAvailable"] is True
    assert manifest["mpsAvailable"] is False
    assert manifest["cudaVersion"] == "12.6"
    assert manifest["cudaDeviceName"] == "NVIDIA GeForce RTX 4080"
    assert manifest["torchVersion"] == "2.8.0+cu126"
    assert manifest["pythonArchitecture"] == "x86_64"
    assert manifest["pythonPlatform"] == "linux-x86_64"
    assert python_platform_info(py_path)["pythonArchitecture"] == "x86_64"


def test_linux_triposr_rejects_unavailable_cuda_and_unconfirmed_cpu(tmp_path, monkeypatch):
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
    ref_mod.refinement_settings = lambda *_a, **_kw: {
        "resolution": 96,
        "densityThreshold": 25.0,
        "removeSmallComponents": False,
        "smoothingIterations": 0,
        "textureResolution": "vertex",
        "targetFaceCount": None,
    }
    ref_mod.check_refinement_memory = lambda *_a, **_kw: None
    monkeypatch.setitem(sys.modules, "sculpt_backend.refinement", ref_mod)

    cache_mod = types.ModuleType("sculpt_backend.scene_cache")
    cache_mod.CACHE_FILENAME = "scene-cache.npz"
    cache_mod.read_scene_cache = lambda *_a, **_kw: (None, None)
    cache_mod.write_scene_cache = lambda *_a, **_kw: None
    cache_mod.validate_source_hash = lambda h: h
    monkeypatch.setitem(sys.modules, "sculpt_backend.scene_cache", cache_mod)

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


def test_linux_runtime_repair_detects_corrupt_weights_or_wrong_elf_and_recovers(tmp_path):
    lockfile = lockfile_for_profile("linux-x64-cuda")
    files = {}
    for name in [*SPEC["artifacts"], "TripoSR/tsr/system.py", "venv/bin/python"]:
        path = tmp_path / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(_make_elf_header(0x3E) if name == "venv/bin/python" else b"linux fixture")
        stat = path.stat()
        files[name] = {"size": stat.st_size, "modifiedNs": stat.st_mtime_ns}

    manifest = {
        "version": SPEC["version"],
        "engine": "triposr",
        "runtimeProfile": "linux-x64-cuda",
        "dependencyLockFile": "requirements.linux-cuda.lock",
        "dependencyLockSha256": checksum(lockfile),
        "modelRevision": SPEC["modelRevision"],
        "sourceRevision": SPEC["sourceRevision"],
        "pythonPlatform": "linux-x86_64",
        "pythonArchitecture": "x86_64",
        "files": files,
    }
    ready = tmp_path / "ready.json"
    ready.write_text(json.dumps(manifest), encoding="utf-8")
    assert validate_install(tmp_path)

    # 1. Corrupt model weights -> repair needed
    ckpt = tmp_path / "models/triposr/model.ckpt"
    ckpt.write_bytes(b"corrupted weight bytes")
    assert not validate_install(tmp_path)

    # 2. Repair restores valid weights + manifest -> healthy again
    ckpt.write_bytes(b"linux fixture")
    st = ckpt.stat()
    manifest["files"]["models/triposr/model.ckpt"] = {"size": st.st_size, "modifiedNs": st.st_mtime_ns}
    ready.write_text(json.dumps(manifest))
    assert validate_install(tmp_path)

    # 3. Truncated/corrupt ready.json -> fails closed
    ready.write_text("{broken json", encoding="utf-8")
    assert not validate_install(tmp_path)


@pytest.mark.skipif(os.name != "posix", reason="POSIX ancestor watchdog test")
def test_setup_runtime_posix_ancestor_watchdog_detects_exit():
    import subprocess
    import time

    # Live ancestor process (grandparent/ancestor via uv run): alive while running, dead after wait()
    ancestor = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(10)"])
    try:
        assert setup_runtime._is_parent_alive(ancestor.pid) is True
        ancestor.terminate()
        ancestor.wait(timeout=5)
        deadline = time.monotonic() + 1.0
        while time.monotonic() < deadline and setup_runtime._is_parent_alive(ancestor.pid):
            time.sleep(0.05)
        assert setup_runtime._is_parent_alive(ancestor.pid) is False
    finally:
        if ancestor.poll() is None:
            ancestor.kill()
            ancestor.wait(timeout=5)
