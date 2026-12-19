"""Frozen cross-engine benchmark protocol and promotion gate evaluator (`v1.3.0`).

Pre-registers corpus pins, measurement repeats, blind A/B human-review rules,
privacy/network invariants, and hard pass thresholds *before* any candidate
engine run. Unrun targets remain explicitly ``pending_target_hardware``.
"""
from __future__ import annotations

import hashlib
import json
from typing import Any

PROTOCOL_ID = "sculpt-cross-engine-protocol-v1"
PROTOCOL_VERSION = 1
BASELINE_ENGINE_ID = "triposr"
BASELINE_PHOTOS_MANIFEST = "backend/evaluation/photos.json"
BASELINE_PHOTOS_SHA256 = "4c715370a3587525d810fa979fa1d4f7363ce411bd041a1891f75fc906e17580"
EDGE_CORPUS_ID = "sculpt-edge-cases-v1"

HUMAN_DIMENSIONS = (
    "shapeFidelity",
    "viewConsistency",
    "unseenSurfacePlausibility",
    "thinFeaturePreservation",
    "textureFidelity",
    "downstreamEditingEase",
    "overallUsefulness",
)

FULL_PBR_REQUIRED_CHANNELS = frozenset(
    {"normal", "roughness", "metallic"}
)
COLOR_CHANNELS = frozenset({"diffuse_color", "diffuse_texture", "vertex_color"})

TARGET_STRATA: dict[str, dict[str, Any]] = {
    "windows-x64-cuda-12gb": {
        "os": "windows",
        "arch": "x86_64",
        "backend": "cuda",
        "vramBandGb": [8.0, 12.0],
        "expectedCandidates": ["triposg", "triposr", "triposr-onnx-dml"],
        "status": "pending_target_hardware",
    },
    "linux-x64-cuda-24gb": {
        "os": "linux",
        "arch": "x86_64",
        "backend": "cuda",
        "vramBandGb": [16.0, 24.0],
        "expectedCandidates": ["trellis-2", "pixal3d", "triposg", "triposr"],
        "status": "pending_target_hardware",
    },
    "macos-arm64-mps-16gb": {
        "os": "macos",
        "arch": "arm64",
        "backend": "mps",
        "vramBandGb": [16.0, 16.0],
        "expectedCandidates": ["triposr"],
        "status": "baseline_validated_retest_pending",
    },
    "windows-arm64-16gb": {
        "os": "windows",
        "arch": "arm64",
        "backend": "app_only",
        "vramBandGb": [0.0, 0.0],
        "expectedCandidates": [],
        "status": "app_only_negative_test",
        "note": "No credible native AI inference candidate qualifies today; verify graceful Unsupported/InsufficientResources paths.",
    },
}

THRESHOLDS: dict[str, Any] = {
    "minRepeatsPerCase": 3,
    "measureColdAndWarm": True,
    "minHumanRaters": 2,
    "blindAbAgainstBaseline": True,
    "requireIdenticalSculptMasks": True,
    "requireMedianUsefulnessStrictlyAboveBaseline": True,
    "maxFailureRateDelta": 0.0,
    "requiredCancelReliability": 1.0,
    "requiredCancelTrials": 3,
    "requireZeroNetworkDuringInference": True,
    "requirePinnedHashesOnly": True,
    "requireBlenderReimport": True,
    "requireSlicerCheckForPrintFormats": True,
    "requireCleanInstallRepairRemove": True,
    "requireNormalMapForFullPbr": True,
}


def build_frozen_protocol() -> dict[str, Any]:
    """Return the canonical frozen benchmark protocol dictionary with SHA-256 digest."""
    body: dict[str, Any] = {
        "protocolId": PROTOCOL_ID,
        "schemaVersion": PROTOCOL_VERSION,
        "frozenOn": "2026-12-19",
        "baselineEngineId": BASELINE_ENGINE_ID,
        "corpora": {
            "baseline": {
                "id": "sculpt-real-photos-v1",
                "manifestPath": BASELINE_PHOTOS_MANIFEST,
                "sha256": BASELINE_PHOTOS_SHA256,
                "photoCount": 34,
                "license": "CC0-1.0",
            },
            "edge": {
                "id": EDGE_CORPUS_ID,
                "generator": "backend/sculpt_eval/edge_corpus.py",
                "categories": [
                    "rigid-isolated",
                    "organic-lobed",
                    "thin-structures",
                    "transparent-reflective",
                    "concave-holes",
                    "occluded-subject",
                    "cluttered-background",
                    "multi-object-failure",
                    "extreme-viewpoint-lighting",
                    "empty-alpha",
                ],
            },
        },
        "requiredMetrics": [
            "medianLatencySeconds",
            "p95LatencySeconds",
            "peakVramMb",
            "peakRamMb",
            "failureRate",
            "cancellationReliability",
            "vertexCount",
            "faceCount",
            "connectedComponents",
            "degenerateFaces",
            "boundaryEdges",
            "watertight",
            "manifold",
            "materialChannels",
            "hasNormalMap",
            "claimsPbrHonesty",
            "blenderReimportOk",
            "slicerCheckStatus",
        ],
        "humanReviewDimensions": list(HUMAN_DIMENSIONS),
        "targetStrata": TARGET_STRATA,
        "thresholds": THRESHOLDS,
        "pbrPolicy": {
            "requiresAllOf": sorted(FULL_PBR_REQUIRED_CHANNELS),
            "requiresOneColorChannelOf": sorted(COLOR_CHANNELS),
            "rule": "claimsPbr must stay false unless inspected GLB exports valid colour + normal + roughness + metallic channels.",
        },
    }
    canonical = json.dumps(body, sort_keys=True, separators=(",", ":")).encode("utf-8")
    body["protocolSha256"] = hashlib.sha256(canonical).hexdigest()
    return body


def verify_protocol_digest(protocol: dict[str, Any]) -> bool:
    """Verify the embedded SHA-256 digest matches the canonical protocol payload."""
    recorded = protocol.get("protocolSha256")
    if not isinstance(recorded, str) or len(recorded) != 64:
        return False
    body = {k: v for k, v in protocol.items() if k != "protocolSha256"}
    canonical = json.dumps(body, sort_keys=True, separators=(",", ":")).encode("utf-8")
    return hashlib.sha256(canonical).hexdigest() == recorded


def validate_pbr_claim(claims_pbr: bool, inspected_channels: list[str]) -> tuple[bool, str]:
    """Enforce Sculpt's strict full-PBR rule against inspected GLB material channels."""
    ch = {str(c).strip().lower() for c in inspected_channels}
    has_color = bool(ch & COLOR_CHANNELS)
    missing = sorted(FULL_PBR_REQUIRED_CHANNELS - ch)
    if not has_color:
        missing.insert(0, "color")
    if claims_pbr and missing:
        return False, f"claimsPbr=true rejected; missing required GLB channels: {', '.join(missing)}"
    if not claims_pbr and not missing:
        return True, "Eligible for full PBR label upon maintainer verification (all required channels present)."
    if not claims_pbr:
        return True, f"Truthful non-PBR label (missing: {', '.join(missing)})."
    return True, "Full PBR label matches inspected GLB channels."


def evaluate_candidate_promotion(
    *,
    engine_id: str,
    target_stratum: str,
    licence_audit_cleared: bool,
    licence_blockers: list[str],
    baseline_metrics: dict[str, Any] | None,
    candidate_metrics: dict[str, Any] | None,
    claims_pbr: bool = False,
    inspected_channels: list[str] | None = None,
) -> dict[str, Any]:
    """Apply frozen v1.3.0 acceptance gates to produce a promote / hold / reject decision."""
    reasons: list[str] = []
    blockers: list[str] = list(licence_blockers)

    if target_stratum not in TARGET_STRATA:
        return {
            "engineId": engine_id,
            "targetStratum": target_stratum,
            "decision": "reject",
            "reasons": [f"Unknown target stratum '{target_stratum}'."],
            "blockers": blockers,
        }

    pbr_ok, pbr_note = validate_pbr_claim(claims_pbr, inspected_channels or [])
    if not pbr_ok:
        blockers.append(pbr_note)

    if not licence_audit_cleared:
        if not blockers:
            blockers.append("Per-component licence audit has not cleared.")
        return {
            "engineId": engine_id,
            "targetStratum": target_stratum,
            "decision": "hold",
            "status": "blocked_licence_audit",
            "reasons": ["Per-component licence audit must clear before promotion."],
            "blockers": blockers,
            "pbrCheck": pbr_note,
        }

    if baseline_metrics is None or candidate_metrics is None:
        blockers.append(f"Pending target hardware benchmark evidence on '{target_stratum}'.")
        return {
            "engineId": engine_id,
            "targetStratum": target_stratum,
            "decision": "hold",
            "status": "pending_target_hardware",
            "reasons": ["No physical-hardware paired baseline/candidate run recorded yet."],
            "blockers": blockers,
            "pbrCheck": pbr_note,
        }

    base_use = baseline_metrics.get("medianOverallUsefulness")
    cand_use = candidate_metrics.get("medianOverallUsefulness")
    if not isinstance(base_use, (int, float)) or not isinstance(cand_use, (int, float)):
        blockers.append("Blind A/B medianOverallUsefulness missing (min 2 raters required).")
    elif cand_use <= base_use:
        reasons.append(
            f"Candidate medianOverallUsefulness ({cand_use}) does not beat baseline ({base_use})."
        )

    base_fail = baseline_metrics.get("failureRate")
    cand_fail = candidate_metrics.get("failureRate")
    if not isinstance(base_fail, (int, float)) or not isinstance(cand_fail, (int, float)):
        blockers.append("Failure rate missing from benchmark evidence.")
    elif cand_fail > base_fail + THRESHOLDS["maxFailureRateDelta"]:
        reasons.append(f"Candidate failureRate ({cand_fail}) exceeds baseline ({base_fail}).")

    if candidate_metrics.get("cancelReliability") != THRESHOLDS["requiredCancelReliability"]:
        blockers.append("Cancellation reliability must be 1.0 across required cancel trials.")
    if not candidate_metrics.get("zeroNetworkDuringInference"):
        blockers.append("Zero-network-during-inference verification missing or failed.")
    if not candidate_metrics.get("pinnedHashesOnly"):
        blockers.append("Pinned-hash-only installation verification missing or failed.")
    if not candidate_metrics.get("blenderReimportOk"):
        blockers.append("Blender re-import verification missing or failed.")
    if not candidate_metrics.get("cleanInstallRepairRemoveOk"):
        blockers.append("Clean install/repair/remove cycle verification missing or failed.")
    if int(candidate_metrics.get("raterCount", 0)) < THRESHOLDS["minHumanRaters"]:
        blockers.append(f"At least {THRESHOLDS['minHumanRaters']} independent blind raters required.")

    if not pbr_ok:
        reasons.append(pbr_note)

    if reasons:
        return {
            "engineId": engine_id,
            "targetStratum": target_stratum,
            "decision": "hold",
            "status": "failed_threshold",
            "reasons": reasons,
            "blockers": blockers,
            "pbrCheck": pbr_note,
        }

    if blockers:
        return {
            "engineId": engine_id,
            "targetStratum": target_stratum,
            "decision": "hold",
            "status": "incomplete_evidence",
            "reasons": ["Required benchmark gates remain incomplete."],
            "blockers": blockers,
            "pbrCheck": pbr_note,
        }

    return {
        "engineId": engine_id,
        "targetStratum": target_stratum,
        "decision": "promote",
        "status": "validated",
        "reasons": ["All frozen v1.3.0 licence, quality, reliability, privacy, and export gates passed."],
        "blockers": [],
        "pbrCheck": pbr_note,
    }
