"""Tests enforcing v1.3.3 promotion decisions and v1.3.4 licence-blocked exclusions."""
from __future__ import annotations

import json
from pathlib import Path
import unittest

from sculpt_eval.protocol import verify_protocol_digest

REPO_ROOT = Path(__file__).resolve().parents[2]

BLOCKED_OR_REJECTED_IDS = {
    "sf3d",
    "stable-fast-3d",
    "hunyuan3d",
    "hunyuan3d-2.1",
    "hunyuan3d-2.0",
    "step1x-3d",
    "openlrm",
    "lrm",
    "zero123plus",
    "instantmesh",
    "crm",
    "wonder3d",
    "lgm",
    "tripo-api",
    "meshy-api",
    "rodin-api",
    "triposg",
    "pixal3d",
}


class PromotionDecisionsTests(unittest.TestCase):
    def test_no_blocked_or_unpromoted_engine_in_live_catalogue(self) -> None:
        live_dir = REPO_ROOT / "backend" / "engines"
        live_ids = set()
        for path in live_dir.glob("*.json"):
            data = json.loads(path.read_text(encoding="utf-8"))
            live_ids.add(data["id"])
            self.assertFalse(data["materialCapabilities"]["claimsPbr"], f"{data['id']} must stay claimsPbr=false")

        self.assertEqual(live_ids, {"triposr", "trellis-2", "trellis-cpp"})
        self.assertTrue(live_ids.isdisjoint(BLOCKED_OR_REJECTED_IDS))

    def test_promotion_decisions_file_matches_frozen_protocol(self) -> None:
        protocol = json.loads(
            (REPO_ROOT / "backend" / "evaluation" / "benchmark-protocol-v1.json").read_text(encoding="utf-8")
        )
        self.assertTrue(verify_protocol_digest(protocol))

        decisions_doc = json.loads(
            (REPO_ROOT / "backend" / "evaluation" / "v1.3-promotion-decisions.json").read_text(encoding="utf-8")
        )
        self.assertEqual(decisions_doc["protocolSha256"], protocol["protocolSha256"])

        by_id = {row["engineId"]: row for row in decisions_doc["decisions"]}
        self.assertEqual(by_id["triposg"]["decision"], "hold")
        self.assertEqual(by_id["triposg"]["status"], "pending_target_hardware")
        self.assertEqual(by_id["pixal3d"]["decision"], "hold")
        self.assertEqual(by_id["pixal3d"]["status"], "blocked_licence_audit")
        self.assertEqual(by_id["sf3d"]["decision"], "defer_licence_blocked")
        self.assertEqual(by_id["hunyuan3d-2.1"]["decision"], "defer_licence_blocked")
        self.assertEqual(by_id["openlrm"]["decision"], "reject")
        self.assertEqual(by_id["cloud-apis"]["decision"], "reject")
        for row in decisions_doc["decisions"]:
            self.assertFalse(row.get("claimsPbr", False))


if __name__ == "__main__":
    unittest.main()
