from pathlib import Path
import ctypes
import json
import os
import platform
import struct
import sys
import sysconfig

SPEC = json.loads((Path(__file__).resolve().parents[1] / "runtime-spec.json").read_text())
UPSTREAM_REVISION = SPEC["sourceRevision"]
MODEL_REVISION = SPEC["modelRevision"]
DINO_REVISION = SPEC["dinoRevision"]

LOCKFILES = {
    "default": "requirements.lock",
    "macos-arm64": "requirements.lock",
    "windows-x64-cuda": "requirements.windows-cuda.lock",
    "linux-x64-cuda": "requirements.linux-cuda.lock",
}


def read_pe_machine(executable: Path) -> str | None:
    """Inspect a Windows PE/COFF header machine field ('x86_64', 'arm64', 'x86')."""
    try:
        with Path(executable).open("rb") as handle:
            header = handle.read(4096)
        if len(header) < 0x40 or header[:2] != b"MZ":
            return None
        pe_offset = struct.unpack_from("<I", header, 0x3C)[0]
        if pe_offset + 6 > len(header) or header[pe_offset : pe_offset + 4] != b"PE\x00\x00":
            return None
        machine = struct.unpack_from("<H", header, pe_offset + 4)[0]
        return {
            0x8664: "x86_64",
            0xAA64: "arm64",
            0x014C: "x86",
        }.get(machine, f"unknown(0x{machine:x})")
    except OSError:
        return None


def read_elf_machine(executable: Path) -> str | None:
    """Inspect a Linux ELF64/ELF32 header e_machine field ('x86_64', 'arm64', 'x86')."""
    try:
        with Path(executable).open("rb") as handle:
            header = handle.read(24)
        if len(header) < 20 or header[:4] != b"\x7fELF":
            return None
        elf_class = header[4]
        endian = header[5]
        if endian not in {1, 2}:
            return None
        fmt = "<H" if endian == 1 else ">H"
        machine = struct.unpack_from(fmt, header, 18)[0]
        if elf_class == 2:
            return {
                0x3E: "x86_64",
                0xB7: "arm64",
            }.get(machine, f"unknown(0x{machine:x})")
        if elf_class == 1 and machine == 0x03:
            return "x86"
        return f"unknown(0x{machine:x})"
    except OSError:
        return None


def runtime_profile_name(explicit: str | None = None) -> str:
    """Resolve the active runtime dependency profile cleanly without silent downgrade."""
    candidate = (explicit or os.environ.get("SCULPT_RUNTIME_PROFILE") or "").strip()
    if candidate:
        if candidate not in LOCKFILES:
            raise ValueError(f"Unsupported runtime profile: {candidate}")
        return candidate
    if sys.platform == "darwin" and platform.machine().lower() in {"arm64", "aarch64"}:
        return "macos-arm64"
    if os.name == "nt":
        pe_arch = read_pe_machine(Path(sys.executable))
        if pe_arch == "x86_64" or (pe_arch is None and sysconfig.get_platform() == "win-amd64"):
            return "windows-x64-cuda"
    if sys.platform.startswith("linux"):
        elf_arch = read_elf_machine(Path(sys.executable))
        if elf_arch == "x86_64" or (
            elf_arch is None
            and (
                platform.machine().lower() in {"x86_64", "amd64"}
                or sysconfig.get_platform() == "linux-x86_64"
            )
        ):
            return "linux-x64-cuda"
    return "default"


def lockfile_for_profile(profile: str | None = None) -> Path:
    resolved = runtime_profile_name(profile)
    filename = LOCKFILES[resolved]
    return Path(__file__).resolve().parents[1] / filename


def python_platform_info(executable: Path | None = None) -> dict[str, str | None]:
    target = Path(executable) if executable is not None else Path(sys.executable)
    arch = read_pe_machine(target) or read_elf_machine(target) or platform.machine().lower()
    return {
        "pythonVersion": platform.python_version(),
        "pythonPlatform": sysconfig.get_platform(),
        "pythonArchitecture": arch,
    }


def runtime_root() -> Path:
    default = Path(__file__).resolve().parents[2] / ".sculpt-runtime"
    return Path(os.environ.get("SCULPT_RUNTIME_DIR", default)).resolve()


def configure_environment(root: Path, offline: bool = True) -> None:
    os.environ["HF_HOME"] = str(root / "cache" / "huggingface")
    os.environ["U2NET_HOME"] = str(root / "models" / "background")
    os.environ.pop("HF_ENDPOINT", None)
    os.environ["HF_HUB_DISABLE_TELEMETRY"] = "1"
    os.environ["HF_HUB_DISABLE_XET"] = "1"
    os.environ["DO_NOT_TRACK"] = "1"
    os.environ["TOKENIZERS_PARALLELISM"] = "false"
    os.environ["PYTHONDONTWRITEBYTECODE"] = "1"
    # MPS unsupported operations may run on CPU, but never silently rerun an
    # entire failed model or raise the OS memory watermark.
    os.environ["PYTORCH_ENABLE_MPS_FALLBACK"] = "1"
    if offline:
        os.environ["HF_HUB_OFFLINE"] = "1"
        os.environ["TRANSFORMERS_OFFLINE"] = "1"
    else:
        os.environ.pop("HF_HUB_OFFLINE", None)
        os.environ.pop("TRANSFORMERS_OFFLINE", None)


def is_parent_alive(parent_pid: int, *, require_direct_parent: bool = False) -> bool:
    """Check whether a parent or ancestor process is still alive without os.kill(pid, 0) on Windows."""
    if parent_pid <= 0:
        return False
    if os.name == "nt":
        if not hasattr(ctypes, "windll"):
            return os.getppid() == parent_pid
        synchronize = 0x00100000
        wait_object_0 = 0x00000000
        error_access_denied = 5
        kernel32 = ctypes.windll.kernel32
        handle = kernel32.OpenProcess(synchronize, False, parent_pid)
        if not handle:
            return kernel32.GetLastError() == error_access_denied
        try:
            return kernel32.WaitForSingleObject(handle, 0) != wait_object_0
        finally:
            kernel32.CloseHandle(handle)
    if require_direct_parent and os.getppid() != parent_pid:
        return False
    try:
        os.kill(parent_pid, 0)
        return True
    except PermissionError:
        return True
    except (ProcessLookupError, OSError):
        return False
