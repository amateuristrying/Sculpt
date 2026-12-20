"""Tests for the shared typed operations catalogue reader (`v1.4.0`)."""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from sculpt_backend import operations


def test_shared_catalogue_is_local_only_and_forbids_remote_descriptors() -> None:
    doc = operations.load_catalogue()
    assert doc["catalogueId"] == "sculpt-operations-v1"
    assert doc["schemaVersion"] == 1
    assert doc["allowsRemoteDescriptors"] is False
    ids = [op["id"] for op in doc["operations"]]
    assert len(ids) == len(set(ids))
    assert "generate.asset" in ids
    assert "inspect.per_view_fit" in ids
    assert "refine.turnaround_fit" in ids
    assert "refine.brush_stroke" in ids
    assert "export.3mf" in ids
    for op in doc["operations"]:
        assert op["capabilities"]["localOnly"] is True
        assert op["capabilities"]["allowsRemoteDescriptor"] is False
        assert op["audit"]["cloudCapable"] is False


def test_python_preflight_rejects_remote_unknown_stale_and_oversized() -> None:
    doc = operations.load_catalogue()
    assert (
        operations.validate_operation_before_launch(
            "inspect.mesh_health", {"isRemoteDescriptor": True}, doc
        )["code"]
        == "REMOTE_DESCRIPTOR_FORBIDDEN"
    )
    assert (
        operations.validate_operation_before_launch("cloud.upload", {}, doc)["code"]
        == "UNKNOWN_OPERATION"
    )
    assert (
        operations.validate_operation_before_launch(
            "refine.brush_stroke",
            {
                "surface": "ui",
                "hasSavedAsset": True,
                "hasMeshBytes": True,
                "meshSha256": "abc",
                "expectedMeshSha256": "xyz",
            },
            doc,
        )["code"]
        == "STALE_MESH_HASH"
    )
    assert (
        operations.validate_operation_before_launch(
            "refine.brush_stroke",
            {
                "surface": "ui",
                "hasSavedAsset": True,
                "hasMeshBytes": True,
                "meshSha256": "abc",
                "expectedMeshSha256": "abc",
                "faceCount": 300_000,
            },
            doc,
        )["code"]
        == "FACE_COUNT_LIMIT_EXCEEDED"
    )
    ok = operations.validate_operation_before_launch(
        "generate.asset",
        {
            "surface": "worker",
            "engineId": "triposr",
            "runtimeInstalled": True,
            "hasSourceImage": True,
        },
        doc,
    )
    assert ok["allowed"] is True
    assert ok["auditEvent"] == "op.generate.asset"
