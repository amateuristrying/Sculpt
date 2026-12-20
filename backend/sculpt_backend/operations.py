"""Shared typed operations catalogue reader for Sculpt Python workers (`v1.4.0`).

Reads the compiled-snapshot `backend/operations/catalogue-v1.json` generated from
Rust so UI, host, CLI, and Python workers validate against the exact same
operation definitions. Remotely downloaded executable descriptors are refused.
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

CATALOGUE_PATH = Path(__file__).resolve().parent.parent / "operations" / "catalogue-v1.json"


def load_catalogue(path: Path | None = None) -> dict[str, Any]:
    target = path or CATALOGUE_PATH
    data = json.loads(target.read_text(encoding="utf-8"))
    if data.get("allowsRemoteDescriptors") is not False:
        raise ValueError("Operations catalogue must forbid remote descriptors")
    if data.get("schemaVersion") != 1:
        raise ValueError(f"Unsupported operations catalogue schema version: {data.get('schemaVersion')}")
    return data


def find_operation(op_id: str, catalogue: dict[str, Any] | None = None) -> dict[str, Any] | None:
    doc = catalogue or load_catalogue()
    for op in doc.get("operations", []):
        if op.get("id") == op_id:
            return op
    return None


def validate_operation_before_launch(
    op_id: str,
    context: dict[str, Any],
    catalogue: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """Validate an operation before executing worker code."""
    if context.get("isRemoteDescriptor"):
        return {
            "operationId": op_id,
            "allowed": False,
            "code": "REMOTE_DESCRIPTOR_FORBIDDEN",
            "reason": "Remotely downloaded executable operation descriptors are forbidden.",
        }
    op = find_operation(op_id, catalogue)
    if op is None:
        return {
            "operationId": op_id,
            "allowed": False,
            "code": "UNKNOWN_OPERATION",
            "reason": f"Operation '{op_id}' is not in the compiled Sculpt operations catalogue.",
        }
    surface = context.get("surface")
    if surface and surface not in op.get("surfaces", []):
        return {
            "operationId": op_id,
            "allowed": False,
            "code": "UNSUPPORTED_SURFACE",
            "reason": f"Operation '{op_id}' is not enabled on surface '{surface}'.",
        }
    caps = op.get("capabilities", {})
    if caps.get("requiresSingleJobSlot") and context.get("activeJobRunning"):
        return {
            "operationId": op_id,
            "allowed": False,
            "code": "JOB_SLOT_BUSY",
            "reason": "Another job is already running.",
        }
    if caps.get("requiresSourceImage") and not context.get("hasSourceImage"):
        return {
            "operationId": op_id,
            "allowed": False,
            "code": "MISSING_SOURCE_IMAGE",
            "reason": f"Operation '{op_id}' requires a local source image.",
        }
    if caps.get("requiresSavedAsset") and not context.get("hasSavedAsset"):
        return {
            "operationId": op_id,
            "allowed": False,
            "code": "MISSING_SAVED_ASSET",
            "reason": f"Operation '{op_id}' requires a saved local library asset.",
        }
    if caps.get("requiresMeshBytes") and not context.get("hasMeshBytes"):
        return {
            "operationId": op_id,
            "allowed": False,
            "code": "MISSING_MESH_DATA",
            "reason": f"Operation '{op_id}' requires readable GLB mesh bytes.",
        }
    if caps.get("requiresRuntime") and not context.get("runtimeInstalled"):
        return {
            "operationId": op_id,
            "allowed": False,
            "code": "RUNTIME_MISSING",
            "reason": f"Operation '{op_id}' requires an installed local inference runtime.",
        }
    supported = caps.get("supportedEngines") or []
    if supported:
        engine_id = context.get("engineId")
        if not engine_id:
            return {
                "operationId": op_id,
                "allowed": False,
                "code": "MISSING_ENGINE_ID",
                "reason": f"Operation '{op_id}' requires an explicit compiled catalogue engineId.",
            }
        if engine_id not in supported:
            return {
                "operationId": op_id,
                "allowed": False,
                "code": "UNSUPPORTED_ENGINE",
                "reason": f"Engine '{engine_id}' is not supported by operation '{op_id}'.",
            }
    if caps.get("requiresMeshHashBinding"):
        actual = context.get("meshSha256")
        expected = context.get("expectedMeshSha256")
        if not actual:
            return {
                "operationId": op_id,
                "allowed": False,
                "code": "MISSING_MESH_HASH",
                "reason": f"Operation '{op_id}' requires meshSha256.",
            }
        if not expected:
            return {
                "operationId": op_id,
                "allowed": False,
                "code": "MISSING_EXPECTED_MESH_HASH",
                "reason": f"Operation '{op_id}' requires expectedMeshSha256.",
            }
        if actual.lower() != expected.lower():
            return {
                "operationId": op_id,
                "allowed": False,
                "code": "STALE_MESH_HASH",
                "reason": "Mesh SHA-256 changed since this operation was prepared.",
            }
    max_faces = caps.get("maxFaceCount")
    face_count = context.get("faceCount")
    if max_faces is not None and face_count is not None and face_count > max_faces:
        return {
            "operationId": op_id,
            "allowed": False,
            "code": "FACE_COUNT_LIMIT_EXCEEDED",
            "reason": f"Mesh has {face_count} faces, exceeding limit {max_faces}.",
        }
    return {
        "operationId": op_id,
        "allowed": True,
        "auditEvent": op.get("audit", {}).get("auditEvent"),
    }
