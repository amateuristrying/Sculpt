"""Checksums at install/repair, file identity before every offline job."""
import hashlib
import json
import os
from pathlib import Path
from .config import LOCKFILES, SPEC, lockfile_for_profile, python_platform_info, runtime_profile_name

BACKEND_DIR = Path(__file__).resolve().parents[1]
LOCKFILE = BACKEND_DIR / 'requirements.lock'
ALLOWED_LOCKFILES = frozenset(LOCKFILES.values())


def checksum(path):
    digest = hashlib.sha256()
    with Path(path).open('rb') as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b''):
            digest.update(chunk)
    return digest.hexdigest()


def find_venv_python_key(root: Path) -> str:
    """Find the relative key for the venv Python executable matching ready.json."""
    for candidate in ('venv/Scripts/python.exe', 'venv/python.exe', 'venv/bin/python'):
        if (root / candidate).exists():
            return candidate
    return 'venv/Scripts/python.exe' if os.name == 'nt' else 'venv/bin/python'


def resolve_manifest_lockfile(manifest: dict) -> Path | None:
    lock_name = manifest.get('dependencyLockFile')
    if lock_name is None:
        return LOCKFILE
    if not isinstance(lock_name, str) or lock_name not in ALLOWED_LOCKFILES:
        return None
    return BACKEND_DIR / lock_name


def validate_install(root):
    try:
        manifest = json.loads((root / 'ready.json').read_text())
        if manifest.get('version') != SPEC['version'] or manifest.get('modelRevision') != SPEC['modelRevision'] or manifest.get('sourceRevision') != SPEC['sourceRevision']:
            return False
        lockfile = resolve_manifest_lockfile(manifest)
        if lockfile is None or not lockfile.is_file():
            return False
        if manifest.get('dependencyLockSha256') != checksum(lockfile):
            return False
        files = manifest['files']
        python_key = None
        for candidate in ('venv/Scripts/python.exe', 'venv/python.exe', 'venv/bin/python'):
            if candidate in files:
                python_key = candidate
                break
        if not python_key:
            return False
        profile = manifest.get('runtimeProfile')
        if profile == 'windows-x64-cuda':
            if python_key not in ('venv/Scripts/python.exe', 'venv/python.exe'):
                return False
            recorded_arch = manifest.get('pythonArchitecture')
            if recorded_arch is not None and recorded_arch != 'x86_64':
                return False
        if profile == 'linux-x64-cuda':
            if python_key != 'venv/bin/python':
                return False
            if manifest.get('dependencyLockFile') != 'requirements.linux-cuda.lock':
                return False
            recorded_arch = manifest.get('pythonArchitecture')
            if recorded_arch is not None and recorded_arch != 'x86_64':
                return False
            recorded_plat = manifest.get('pythonPlatform')
            if recorded_plat is not None and recorded_plat != 'linux-x86_64':
                return False
        for required in [*SPEC['artifacts'], 'TripoSR/tsr/system.py', python_key]:
            if required not in files:
                return False
        for name, expected in files.items():
            path = root / name
            if Path(name).is_absolute() or '..' in Path(name).parts:
                return False
            stat = path.stat()
            if stat.st_size != expected['size'] or stat.st_mtime_ns != expected['modifiedNs']:
                return False
        return True
    except (OSError, ValueError, KeyError, TypeError):
        return False


def write_verified_manifest(root, extra_files=(), runtime_profile: str | None = None):
    import torch
    import psutil
    import rembg
    import skimage
    import xatlas
    import fast_simplification

    profile = runtime_profile_name(runtime_profile)
    lockfile = lockfile_for_profile(profile)
    files = {}
    for name, expected in SPEC['artifacts'].items():
        if checksum(root / name) != expected:
            raise ValueError(f'Checksum mismatch for {name}. Remove the damaged file and retry setup.')
    python_key = find_venv_python_key(root)
    names = [*SPEC['artifacts'], python_key, *extra_files]
    names += [Path(module.__file__).relative_to(root).as_posix() for module in (torch, psutil, rembg, skimage, xatlas, fast_simplification)]
    names += [path.relative_to(root).as_posix() for path in (root / 'TripoSR' / 'tsr').rglob('*.py')]
    for name in names:
        stat = (root / name).stat()
        files[name] = {'size': stat.st_size, 'modifiedNs': stat.st_mtime_ns}
    mps_avail = torch.backends.mps.is_available() if hasattr(torch.backends, 'mps') else False
    cuda_avail = torch.cuda.is_available() if hasattr(torch, 'cuda') else False
    cuda_version = torch.version.cuda if hasattr(torch, 'version') else None
    cuda_device = torch.cuda.get_device_name(0) if cuda_avail else None
    py_info = python_platform_info(root / python_key)
    manifest = {
        'version': SPEC['version'],
        'engine': 'triposr',
        'runtimeProfile': profile,
        'dependencyLockFile': lockfile.name,
        'dependencyLockSha256': checksum(lockfile),
        'modelRevision': SPEC['modelRevision'],
        'sourceRevision': SPEC['sourceRevision'],
        'torchVersion': torch.__version__,
        'mpsAvailable': mps_avail,
        'cudaAvailable': cuda_avail,
        'cudaVersion': cuda_version,
        'cudaDeviceName': cuda_device,
        **py_info,
        'files': files,
    }
    temporary = root / 'ready.json.tmp'
    temporary.write_text(json.dumps(manifest, indent=2))
    temporary.replace(root / 'ready.json')
