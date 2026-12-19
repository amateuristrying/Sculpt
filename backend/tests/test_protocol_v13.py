"""Unit tests for the frozen v1.3.0 cross-engine benchmark protocol and promotion gates."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import unittest

from sculpt_eval.protocol import (
    BASELINE_PHOTOS_MANIFEST,
    BASELINE_PHOTOS_SHA256,
    build_frozen_protocol,
    evaluate_candidate_promotion,
    validate_pbr_claim,
    verify_protocol_digest,
)

REPO_ROOT = Path(__file__).resolve().parents[2]


class BenchmarkProtocolV13Tests(unittest.TestCase):
    def test_frozen_protocol_matches_checked_in_file_and_photos_hash(self) -> None:
        photos_bytes = (REPO_ROOT / BASELINE_PHOTOS_MANIFEST).read_bytes().replace(b"\r\n", b"\n")
        self.assertEqual(hashlib.sha256(photos_bytes).hexdigest(), BASELINE_PHOTOS_SHA256)

        generated = build_frozen_protocol()
        self.assertTrue(verify_protocol_digest(generated))

        checked_in_path = REPO_ROOT / "backend" / "evaluation" / "benchmark-protocol-v1.json"
        checked_in = json.loads(checked_in_path.read_text(encoding="utf-8"))
        self.assertEqual(checked_in, generated)
        self.assertTrue(verify_protocol_digest(checked_in))

        tampered = dict(checked_in)
        tampered["baselineEngineId"] = "other"
        self.assertFalse(verify_protocol_digest(tampered))

    def test_pbr_gate_requires_normal_roughness_metallic_and_color(self) -> None:
        ok, _ = validate_pbr_claim(True, ["diffuse_color", "roughness", "metallic"])
        self.assertFalse(ok)
        ok, _ = validate_pbr_claim(False, ["diffuse_color", "roughness", "metallic"])
        self.assertTrue(ok)
        ok, _ = validate_pbr_claim(True, ["diffuse_color", "normal", "roughness", "metallic"])
        self.assertTrue(ok)

    def test_promotion_gate_blocks_unrun_or_uncleared_and_promotes_passing(self) -> None:
        blocked = evaluate_candidate_promotion(
            engine_id="pixal3d",
            target_stratum="linux-x64-cuda-24gb",
            licence_audit_cleared=False,
            licence_blockers=["DINOv3 mirror omitted from NOTICE"],
            baseline_metrics=None,
            candidate_metrics=None,
            claims_pbr=False,
            inspected_channels=["diffuse_color", "roughness", "metallic"],
        )
        self.assertEqual(blocked["decision"], "hold")
        self.assertEqual(blocked["status"], "blocked_licence_audit")

        pending = evaluate_candidate_promotion(
            engine_id="triposg",
            target_stratum="windows-x64-cuda-12gb",
            licence_audit_cleared=True,
            licence_blockers=[],
            baseline_metrics=None,
            candidate_metrics=None,
            claims_pbr=False,
            inspected_channels=["vertex_color"],
        )
        self.assertEqual(pending["decision"], "hold")
        self.assertEqual(pending["status"], "pending_target_hardware")

        failing = evaluate_candidate_promotion(
            engine_id="triposg",
            target_stratum="windows-x64-cuda-12gb",
            licence_audit_cleared=True,
            licence_blockers=[],
            baseline_metrics={"medianOverallUsefulness": 3.5, "failureRate": 0.05},
            candidate_metrics={
                "medianOverallUsefulness": 4.2,
                "failureRate": 0.12,
                "cancelReliability": 1.0,
                "zeroNetworkDuringInference": True,
                "pinnedHashesOnly": True,
                "blenderReimportOk": True,
                "cleanInstallRepairRemoveOk": True,
                "raterCount": 2,
            },
            claims_pbr=False,
            inspected_channels=["vertex_color"],
        )
        self.assertEqual(failing["decision"], "hold")
        self.assertEqual(failing["status"], "failed_threshold")

        passing = evaluate_candidate_promotion(
            engine_id="triposg",
            target_stratum="windows-x64-cuda-12gb",
            licence_audit_cleared=True,
            licence_blockers=[],
            baseline_metrics={"medianOverallUsefulness": 3.5, "failureRate": 0.05},
            candidate_metrics={
                "medianOverallUsefulness": 4.1,
                "failureRate": 0.03,
                "cancelReliability": 1.0,
                "zeroNetworkDuringInference": True,
                "pinnedHashesOnly": True,
                "blenderReimportOk": True,
                "cleanInstallRepairRemoveOk": True,
                "raterCount": 2,
            },
            claims_pbr=False,
            inspected_channels=["vertex_color"],
        )
        self.assertEqual(passing["decision"], "promote")


if __name__ == "__main__":
    unittest.main()
