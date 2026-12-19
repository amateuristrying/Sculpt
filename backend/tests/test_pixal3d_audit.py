"""Unit tests for the Pixal3D aux-licence audit and single-image subset gate (`v1.3.2`)."""
from __future__ import annotations

import json
from pathlib import Path
import unittest

from sculpt_backend.pixal3d_audit import (
    FULL_REPO_SIZE_BYTES,
    PIXAL3D_COMPONENT_AUDIT,
    evaluate_pixal3d_audit,
)

REPO_ROOT = Path(__file__).resolve().parents[2]


class Pixal3DAuditTests(unittest.TestCase):
    def test_audit_blocks_adoption_on_unresolved_aux_dependencies(self) -> None:
        result = evaluate_pixal3d_audit()
        self.assertTrue(result["adoptionBlocked"])
        self.assertEqual(result["decision"], "hold_blocked")
        self.assertFalse(result["claimsPbr"])
        self.assertIn("DINOv3 mirror", result["noticeDiscrepancies"])
        self.assertIn("nvdiffrast (via TRELLIS.2 env)", result["noticeDiscrepancies"])
        self.assertTrue(any("nvdiffrast" in b for b in result["blockers"]))
        self.assertTrue(any("DINOv3" in b for b in result["blockers"]))

    def test_audit_refuses_whole_46gb_repo_mirror_and_multiview_bundle(self) -> None:
        cleared = [dict(c, status="cleared") for c in PIXAL3D_COMPONENT_AUDIT]
        too_big = evaluate_pixal3d_audit(cleared, subset_download_bytes=FULL_REPO_SIZE_BYTES)
        self.assertTrue(too_big["adoptionBlocked"])
        self.assertTrue(any("whole-repo mirror" in b.lower() for b in too_big["blockers"]))

        mv = evaluate_pixal3d_audit(cleared, includes_multiview_weights=True)
        self.assertTrue(mv["adoptionBlocked"])

        ok = evaluate_pixal3d_audit(cleared, subset_download_bytes=12_000_000_000, includes_multiview_weights=False)
        self.assertFalse(ok["adoptionBlocked"])
        self.assertEqual(ok["decision"], "eligible_for_benchmark")

    def test_spike_descriptor_is_blocked_and_non_pbr(self) -> None:
        desc = json.loads(
            (REPO_ROOT / "backend" / "engines" / "spikes" / "pixal3d.json").read_text(encoding="utf-8")
        )
        self.assertTrue(desc["spikeOnly"])
        self.assertTrue(desc["adoptionBlocked"])
        self.assertFalse(desc["implemented"])
        self.assertFalse(desc["materialCapabilities"]["claimsPbr"])
        self.assertTrue(desc["modelDownload"]["subsetPolicy"]["refuseWholeRepoMirror"])


if __name__ == "__main__":
    unittest.main()
