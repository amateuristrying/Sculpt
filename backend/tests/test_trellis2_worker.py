"""Focused tests for official TRELLIS.2 descriptor, worker contract, GLB map inspection, and Linux/CUDA gates."""
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
from unittest import mock

import pytest

from sculpt_backend import trellis2
from sculpt_backend.protocol import parse_envelope

BACKEND_DIR = Path(__file__).resolve().parents[1]
WORKER = BACKEND_DIR / "trellis2_worker.py"


def _build_glb(gltf_doc: dict, bin_bytes: bytes = b"") -> bytes:
    json_bytes = json.dumps(gltf_doc, separators=(",", ":")).encode("utf-8")
    while len(json_bytes) % 4 != 0:
        json_bytes += b" "
    bin_padded = bin_bytes
    while len(bin_padded) % 4 != 0:
        bin_padded += b"\x00"
    total_len = 12 + 8 + len(json_bytes) + (8 + len(bin_padded) if bin_padded else 0)
    out = bytearray()
    out += b"glTF"
    out += struct.pack("<II", 2, total_len)
    out += struct.pack("<II", len(json_bytes), 0x4E4F534A)
    out += json_bytes
    if bin_padded:
        out += struct.pack("<II", len(bin_padded), 0x004E4942)
        out += bin_padded
    return bytes(out)


def _minimal_png(width: int, height: int) -> bytes:
    # Header + IHDR only is sufficient for dimension extraction in inspect_exported_glb.
    return b"\x89PNG\r\n\x1a\n" + struct.pack(">I", 13) + b"IHDR" + struct.pack(">II", width, height) + b"\x08\x06\x00\x00\x00" + b"\x00\x00\x00\x00"


def test_trellis2_descriptor_and_runtime_spec_align_and_pin_upstream():
    descriptor = json.loads((BACKEND_DIR / "engines" / "trellis2.json").read_text(encoding="utf-8"))
    spec = json.loads((BACKEND_DIR / "trellis2-runtime-spec.json").read_text(encoding="utf-8"))

    assert descriptor["id"] == "trellis-2"
    assert descriptor["implemented"] is True
    assert descriptor["adapter"] == "trellis2"
    assert descriptor["engineRevision"] == spec["sourceRevision"] == "75fbf0183001ed9876c8dbb35de6b68552ee08bd"
    assert descriptor["modelDownload"]["optIn"] is True
    assert descriptor["modelDownload"]["upstreamHost"] == "huggingface.co"
    assert descriptor["modelDownload"]["upstreamRepository"] == "microsoft/TRELLIS.2-4B"
    assert descriptor["modelDownload"]["modelRevision"] == spec["modelRevision"]
    assert descriptor["resourceThresholds"]["vramMinGb"] == 24.0
    assert descriptor["resourceThresholds"]["ramMinGb"] == 32.0
    assert descriptor["materialCapabilities"]["claimsPbr"] is False
    assert descriptor["materialCapabilities"]["channels"] == ["diffuse_color", "roughness", "metallic"]

    # Every pinned artifact in runtime spec must exist in descriptor with matching SHA-256
    by_file = {a["filename"]: a for a in descriptor["modelDownload"]["artifacts"]}
    for filename, expected_sha in spec["artifacts"].items():
        assert filename in by_file
        assert by_file[filename]["sha256"] == expected_sha
        assert by_file[filename]["upstreamHost"] == "huggingface.co"
        assert by_file[filename]["upstreamUrl"].startswith("https://huggingface.co/")

    # Linux x64 CUDA target must remain experimental until real hardware proof exists; CPU unsupported.
    linux_cuda = next(
        t for t in descriptor["targets"] if t["platform"] == "linux" and t["architecture"] == "x86_64"
    )
    assert linux_cuda["validated"] is False
    assert linux_cuda["validationStatus"] == "experimental"
    assert linux_cuda["minimumVramGb"] == 24.0
    cpu_target = next(t for t in descriptor["targets"] if t["device"] == "cpu")
    assert cpu_target["validationStatus"] == "unsupported"


def test_trellis2_glb_inspector_distinguishes_basecolor_metallic_roughness_from_full_pbr(tmp_path: Path):
    base_png = _minimal_png(1024, 1024)
    mr_png = _minimal_png(1024, 1024)
    bin_blob = base_png + mr_png
    doc = {
        "asset": {"version": "2.0"},
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": len(base_png)},
            {"buffer": 0, "byteOffset": len(base_png), "byteLength": len(mr_png)},
        ],
        "images": [
            {"bufferView": 0, "mimeType": "image/png"},
            {"bufferView": 1, "mimeType": "image/png"},
        ],
        "materials": [
            {
                "pbrMetallicRoughness": {
                    "baseColorTexture": {"index": 0},
                    "metallicRoughnessTexture": {"index": 1},
                }
            }
        ],
        "accessors": [
            {"count": 120, "type": "VEC3"},
            {"count": 300, "type": "SCALAR"},
        ],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1, "material": 0}]}],
    }
    glb_path = tmp_path / "trellis2-out.glb"
    glb_path.write_bytes(_build_glb(doc, bin_blob))

    info = trellis2.inspect_exported_glb(glb_path)
    assert info["vertices"] == 120
    assert info["faces"] == 100
    assert info["materialChannels"] == ["diffuse_color", "roughness", "metallic"]
    assert info["hasNormalMap"] is False
    assert info["pbr"] is False
    assert info["textures"][0]["width"] == 1024
    assert info["textures"][1]["height"] == 1024


def test_trellis2_rejects_cpu_and_non_linux_or_missing_cuda_operators(tmp_path: Path):
    with pytest.raises(ValueError, match="requires CUDA"):
        trellis2.generate({"device": "cpu", "sourcePath": "a.png", "outputPath": "b.glb"}, tmp_path, lambda *_: None)

    with mock.patch.object(sys, "platform", "win32"):
        with pytest.raises(RuntimeError, match="only targets Linux x86_64"):
            trellis2.check_trellis2_environment(tmp_path)

    with mock.patch.object(sys, "platform", "linux"), mock.patch(
        "sculpt_backend.trellis2.read_elf_machine", return_value="arm64"
    ):
        with pytest.raises(RuntimeError, match="x86_64"):
            trellis2.check_trellis2_environment(tmp_path)

    with mock.patch.object(sys, "platform", "linux"), mock.patch(
        "sculpt_backend.trellis2.read_elf_machine", return_value="x86_64"
    ), mock.patch("importlib.import_module", side_effect=ImportError("no module")):
        with pytest.raises(RuntimeError, match="Missing required TRELLIS.2 Python/CUDA operator"):
            trellis2.check_trellis2_environment(tmp_path)


def test_trellis2_worker_probe_and_missing_request_emit_valid_protocol(tmp_path: Path):
    env = {
        **os.environ,
        "PYTHONPATH": str(BACKEND_DIR),
        "SCULPT_RUNTIME_DIR": str(tmp_path),
        "HF_ENDPOINT": "https://hf-mirror.com",
    }
    probe = subprocess.run(
        [sys.executable, str(WORKER), "--probe"],
        capture_output=True,
        text=True,
        env=env,
        timeout=15,
    )
    assert probe.returncode == 0
    lines = [line for line in probe.stdout.splitlines() if line.strip()]
    assert len(lines) == 1
    envelope = parse_envelope(lines[0])
    assert envelope["type"] == "probe"
    assert envelope["engine"] == "trellis-2"
    assert envelope["installed"] is False

    req_file = tmp_path / "request.json"
    req_file.write_text(
        json.dumps(
            {
                "jobId": "trellis2-test-job",
                "device": "cpu",
                "sourcePath": str(tmp_path / "src.png"),
                "outputPath": str(tmp_path / "mesh.glb"),
            }
        ),
        encoding="utf-8",
    )
    run = subprocess.run(
        [sys.executable, str(WORKER), "--request", str(req_file)],
        capture_output=True,
        text=True,
        env=env,
        timeout=15,
    )
    assert run.returncode == 1
    envelopes = [parse_envelope(line) for line in run.stdout.splitlines() if line.strip()]
    assert [e["type"] for e in envelopes] == ["accepted", "error"]
    assert envelopes[1]["code"] == "TRELLIS2_WORKER_ERROR"
    assert "requires CUDA" in envelopes[1]["message"]


def test_trellis2_generate_wires_local_pipeline_mask_ovoxel_and_metrics(tmp_path: Path):
    from types import SimpleNamespace

    src_path = tmp_path / "input.png"
    src_path.write_bytes(_minimal_png(64, 64))
    mask_path = tmp_path / "mask.png"
    mask_path.write_bytes(_minimal_png(64, 64))
    out_path = tmp_path / "out" / "mesh.glb"

    class FakeImageObject:
        def __init__(self, mode: str = "RGB", size: tuple[int, int] = (64, 64)):
            self.mode = mode
            self.size = size

        def convert(self, mode: str):
            return FakeImageObject(mode=mode, size=self.size)

        def resize(self, size: tuple[int, int], _resample=None):
            return FakeImageObject(mode=self.mode, size=size)

        def putalpha(self, alpha):
            assert alpha.mode == "L"
            self.mode = "RGBA"

    fake_image_module = SimpleNamespace(
        open=lambda p: FakeImageObject(mode="RGB", size=(64, 64))
        if Path(p).is_file()
        else (_ for _ in ()).throw(FileNotFoundError(p)),
        Resampling=SimpleNamespace(BILINEAR=2),
    )
    fake_pil = SimpleNamespace(Image=fake_image_module)

    base_png = _minimal_png(2048, 2048)
    mr_png = _minimal_png(2048, 2048)
    glb_bytes = _build_glb(
        {
            "asset": {"version": "2.0"},
            "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": len(base_png)},
                {"buffer": 0, "byteOffset": len(base_png), "byteLength": len(mr_png)},
            ],
            "images": [
                {"bufferView": 0, "mimeType": "image/png"},
                {"bufferView": 1, "mimeType": "image/png"},
            ],
            "materials": [
                {
                    "pbrMetallicRoughness": {
                        "baseColorTexture": {"index": 0},
                        "metallicRoughnessTexture": {"index": 1},
                    }
                }
            ],
            "accessors": [{"count": 24, "type": "VEC3"}, {"count": 36, "type": "SCALAR"}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1, "material": 0}]}],
        },
        base_png + mr_png,
    )

    class FakeMesh:
        vertices = "verts"
        faces = "faces"
        attrs = "attrs"
        coords = "coords"
        layout = "layout"
        voxel_size = 0.01

        def simplify(self, limit):
            assert limit == 16777216

    class FakePipeline:
        @classmethod
        def from_pretrained(cls, model_dir, local_files_only=False):
            assert local_files_only is True
            assert Path(model_dir) == tmp_path / "models" / "trellis-2"
            return cls()

        def cuda(self):
            return self

        def run(self, image, pipeline_type=None):
            assert image.mode == "RGBA"
            assert pipeline_type == "1024"
            return [FakeMesh()]

    class FakeGlb:
        def export(self, dest, extension_webp=False):
            assert extension_webp is False
            Path(dest).write_bytes(glb_bytes)

    fake_torch = SimpleNamespace(
        __version__="2.6.0+cu124",
        version=SimpleNamespace(cuda="12.4"),
        cuda=SimpleNamespace(
            is_available=lambda: True,
            reset_peak_memory_stats=lambda: None,
            max_memory_allocated=lambda: 21 * 1024**3,
        ),
    )
    fake_pipelines = SimpleNamespace(Trellis2ImageTo3DPipeline=FakePipeline)
    fake_ovoxel = SimpleNamespace(
        postprocess=SimpleNamespace(to_glb=lambda **kwargs: FakeGlb())
    )
    stages = []
    fake_env = {
        "installed": True,
        "cudaAvailable": True,
        "cudaVersion": "12.4",
        "cudaDeviceName": "NVIDIA RTX 6000 Ada",
        "vramTotalGb": 48.0,
        "torchVersion": "2.6.0+cu124",
        "operators": {op: True for op in trellis2.REQUIRED_OPERATORS},
    }

    with mock.patch("sculpt_backend.trellis2.check_trellis2_environment", return_value=fake_env), mock.patch.dict(
        sys.modules,
        {
            "PIL": fake_pil,
            "PIL.Image": fake_image_module,
            "torch": fake_torch,
            "trellis2": SimpleNamespace(),
            "trellis2.pipelines": fake_pipelines,
            "o_voxel": fake_ovoxel,
        },
    ):
        metrics = trellis2.generate(
            {
                "device": "cuda",
                "quality": "high",
                "sourcePath": str(src_path),
                "maskPath": str(mask_path),
                "outputPath": str(out_path),
                "background": "auto",
            },
            tmp_path,
            lambda s, p, m: stages.append((s, p, m)),
        )

    assert out_path.is_file()
    assert metrics["engine"] == "trellis-2"
    assert metrics["device"] == "cuda"
    assert metrics["pipelineType"] == "1024"
    assert metrics["vramTotalGb"] == 48.0
    assert metrics["peakVramMb"] == 21504.0
    assert metrics["materialChannels"] == ["diffuse_color", "roughness", "metallic"]
    assert metrics["hasNormalMap"] is False
    assert metrics["pbr"] is False
    assert metrics["canRefine"] is False
    assert [s[0] for s in stages] == ["analyzing", "loading", "geometry", "surface", "preparing"]

