"""Installer used by both Tauri and the developer CLI. No shell or global pip."""
import ctypes
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import threading
import time
import signal
import urllib.request

from sculpt_backend.config import (
    SPEC,
    UPSTREAM_REVISION,
    is_parent_alive,
    lockfile_for_profile,
    read_elf_machine,
    read_pe_machine,
    runtime_profile_name,
    runtime_root,
)
from sculpt_backend.health import checksum
from sculpt_backend.protocol import progress, emit


def python_executable(root: Path) -> Path:
    """Resolve the python executable path in the virtual environment across platforms."""
    if os.name == 'nt':
        scripts_py = root / 'venv' / 'Scripts' / 'python.exe'
        if scripts_py.exists():
            return scripts_py
        venv_py = root / 'venv' / 'python.exe'
        if venv_py.exists():
            return venv_py
        return scripts_py
    return root / 'venv' / 'bin' / 'python'


def has_windows_cuda_driver() -> bool:
    """Check whether the NVIDIA CUDA driver API DLL is present on Windows."""
    if os.name != 'nt':
        return False
    sysroot = Path(os.environ.get('SystemRoot', r'C:\Windows'))
    return (sysroot / 'System32' / 'nvcuda.dll').is_file()


def has_linux_cuda_driver() -> bool:
    """Check whether an NVIDIA CUDA driver is present on Linux."""
    if not sys.platform.startswith('linux'):
        return False
    if Path('/proc/driver/nvidia/version').is_file():
        return True
    for lib in (
        '/usr/lib/x86_64-linux-gnu/libcuda.so.1',
        '/usr/lib64/libcuda.so.1',
        '/usr/lib/libcuda.so.1',
        '/lib/x86_64-linux-gnu/libcuda.so.1',
        '/usr/lib/wsl/lib/libcuda.so.1',
    ):
        if Path(lib).is_file():
            return True
    nvidia_smi = shutil.which('nvidia-smi')
    if nvidia_smi:
        try:
            res = subprocess.run(
                [nvidia_smi, '--query-gpu=name', '--format=csv,noheader'],
                capture_output=True,
                text=True,
                timeout=5,
            )
            return res.returncode == 0 and bool(res.stdout.strip())
        except (OSError, subprocess.SubprocessError):
            return False
    return False


def _is_parent_alive(parent_pid: int) -> bool:
    """Check parent liveness safely across POSIX and Windows."""
    return is_parent_alive(parent_pid)


def verify_python_architecture(python: Path, profile: str) -> dict:
    """Validate the resolved venv Python executable matches the target profile ABI."""
    if not python.is_file():
        raise RuntimeError(f'Python executable not found after venv creation: {python}')
    if profile == 'windows-x64-cuda':
        pe_arch = read_pe_machine(python)
        if pe_arch != 'x86_64':
            raise ValueError(
                f'Windows x64 runtime requires a 64-bit x86_64 Python executable (found {pe_arch or "unknown"} at {python}).'
            )
    if profile == 'linux-x64-cuda':
        elf_arch = read_elf_machine(python)
        if elf_arch is not None and elf_arch != 'x86_64':
            raise ValueError(
                f'Linux x64 runtime requires a 64-bit x86_64 ELF Python executable (found {elf_arch} at {python}).'
            )
    probe = subprocess.run(
        [
            str(python),
            '-c',
            'import json, sys, sysconfig; print(json.dumps({"major": sys.version_info[0], "minor": sys.version_info[1], "bits": 64 if sys.maxsize > 2**32 else 32, "platform": sysconfig.get_platform()}))',
        ],
        capture_output=True,
        text=True,
        check=True,
    )
    info = json.loads(probe.stdout.strip().splitlines()[-1])
    if info['major'] != 3 or info['minor'] != 11 or info['bits'] != 64:
        raise ValueError(
            f'Sculpt runtime requires 64-bit Python 3.11 (found {info["major"]}.{info["minor"]} {info["bits"]}-bit).'
        )
    if profile == 'windows-x64-cuda' and info['platform'] != 'win-amd64':
        raise ValueError(
            f'Windows x64 CUDA runtime requires win-amd64 Python (found {info["platform"]}).'
        )
    if profile == 'linux-x64-cuda' and info['platform'] != 'linux-x86_64':
        raise ValueError(
            f'Linux x64 CUDA runtime requires linux-x86_64 Python (found {info["platform"]}).'
        )
    return info


def install_plan_for_profile(profile: str) -> dict:
    """Return lockfile and uv install flags for a validated runtime profile."""
    resolved = runtime_profile_name(profile)
    lockfile = lockfile_for_profile(resolved)
    extra_args: list[str] = []
    if resolved in {'windows-x64-cuda', 'linux-x64-cuda'}:
        extra_args = ['--torch-backend', 'cu126']
    return {
        'profile': resolved,
        'lockfile': lockfile,
        'uvInstallArgs': extra_args,
    }


def install_source(root):
    source = root / 'TripoSR'
    archive = root / 'source.tar.gz'
    partial = root / 'source.tar.gz.part'
    if not archive.is_file() or checksum(archive) != SPEC['sourceArchiveSha256']:
        with urllib.request.urlopen(f'https://codeload.github.com/VAST-AI-Research/TripoSR/tar.gz/{UPSTREAM_REVISION}', timeout=90) as response, partial.open('wb') as output:
            shutil.copyfileobj(response, output)
        if checksum(partial) != SPEC['sourceArchiveSha256']:
            if partial.exists():
                partial.unlink()
            raise ValueError('The engine source download failed its checksum. Retry setup.')
        partial.replace(archive)
    if checksum(archive) != SPEC['sourceArchiveSha256']:
        if archive.exists():
            archive.unlink()
        raise ValueError('The engine source download failed its checksum. Retry setup.')
    with tarfile.open(archive, 'r:gz') as packed:
        prefix = f'TripoSR-{UPSTREAM_REVISION}/'
        for member in packed.getmembers():
            if member.issym() or member.islnk():
                raise ValueError(f'Unsafe link entry in engine archive: {member.name}')
            if not member.isfile() or not member.name.startswith(prefix):
                continue
            # Path traversal validation
            member_path = Path(member.name)
            if member_path.is_absolute() or '..' in member_path.parts:
                raise ValueError(f'Unsafe engine archive path: {member.name}')
            relative = Path(member.name[len(prefix):])
            if relative.is_absolute() or '..' in relative.parts:
                raise ValueError(f'Unsafe engine archive path: {member.name}')
            target = (source / relative).resolve()
            source_resolved = source.resolve()
            if not target.is_relative_to(source_resolved):
                raise ValueError(f'Unsafe engine archive path escapes source directory: {member.name}')
            target.parent.mkdir(parents=True, exist_ok=True)
            with packed.extractfile(member) as data, target.open('wb') as output:
                shutil.copyfileobj(data, output)


def main():
    if os.environ.get('SCULPT_PARENT_PID'):
        parent_pid = int(os.environ['SCULPT_PARENT_PID'])
        def watch_app():
            while True:
                if not _is_parent_alive(parent_pid):
                    if hasattr(os, 'killpg') and hasattr(os, 'getpgrp'):
                        try:
                            os.killpg(os.getpgrp(), signal.SIGKILL)
                        except OSError:
                            pass
                    os._exit(1)
                time.sleep(1)
        threading.Thread(target=watch_app, daemon=True).start()
    root = runtime_root()
    backend = Path(__file__).resolve().parent
    profile = runtime_profile_name()
    if profile == 'windows-x64-cuda' and not has_windows_cuda_driver() and os.environ.get('SCULPT_ALLOW_NO_CUDA_PROBE') != '1':
        raise ValueError(
            'NVIDIA CUDA driver (nvcuda.dll) was not detected. TripoSR on Windows x64 currently requires a compatible NVIDIA GPU and driver; Sculpt does not silently fall back to CPU.'
        )
    if profile == 'linux-x64-cuda' and not has_linux_cuda_driver() and os.environ.get('SCULPT_ALLOW_NO_CUDA_PROBE') != '1':
        raise ValueError(
            'NVIDIA CUDA driver (libcuda.so.1 / nvidia-smi) was not detected. TripoSR on Ubuntu x64 currently requires a compatible NVIDIA GPU and proprietary driver; Sculpt does not silently fall back to CPU.'
        )
    plan = install_plan_for_profile(profile)
    uv = os.environ.get('SCULPT_UV') or shutil.which('uv')
    if not uv:
        raise ValueError('Open runtime setup in Sculpt, or install uv before using this developer command.')
    root.mkdir(parents=True, exist_ok=True)
    if shutil.disk_usage(root).free < 5 * 1024**3:
        raise ValueError('At least 5 GB free disk space is required for runtime setup.')
    creationflags = getattr(subprocess, 'CREATE_NO_WINDOW', 0) if os.name == 'nt' else 0
    progress('python', 12, 'Preparing an isolated Python environment')
    python = python_executable(root)
    if not python.exists():
        subprocess.run([uv, 'venv', '--python', '3.11', str(root / 'venv')], check=True, stdout=sys.stderr, creationflags=creationflags)
    python = python_executable(root)
    verify_python_architecture(python, profile)
    progress('dependencies', 25, 'Installing verified runtime dependencies')
    subprocess.run(
        [
            uv,
            'pip',
            'install',
            '--python',
            str(python),
            '--require-hashes',
            *plan['uvInstallArgs'],
            '-r',
            str(plan['lockfile']),
        ],
        check=True,
        stdout=sys.stderr,
        creationflags=creationflags,
    )
    progress('engine', 42, 'Preparing the pinned reconstruction engine')
    install_source(root)
    subprocess.run(
        [str(python), str(backend / 'download_models.py')],
        check=True,
        env={**os.environ, 'SCULPT_RUNTIME_DIR': str(root), 'SCULPT_RUNTIME_PROFILE': profile},
        creationflags=creationflags,
    )


if __name__ == '__main__':
    try:
        main()
    except Exception as error:
        emit('error', message=str(error))
        raise SystemExit(1)
