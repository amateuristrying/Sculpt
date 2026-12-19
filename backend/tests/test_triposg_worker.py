"""Unit tests for the experimental TripoSG consumer-CUDA spike (`v1.3.1`)."""
from __future__ import annotations

import json
from pathlib import Path
import unittest

from sculpt_backend.triposg import (
    TRIPOSG_SPEC,
    generate,
    per_engine_venv_dir,
    validate_rmbg_bypass,
)

REPO_ROOT = Path(__file__).resolve().parents[2]


class TripoSGSpikeTests(unittest.TestCase):
    def test_descriptor_is_experimental_spike_mit_and_non_pbr(self) -> None:
        desc = json.loads(
            (REPO_ROOT / "backend" / "engines" / "spikes" / "triposg.json").read_text(encoding="utf-8")
        )
        self.assertEqual(desc["id"], "triposg")
        self.assertEqual(desc["licenseIdentifier"], "MIT")
        self.assertEqual(desc["modelDownload"]["weightLicenseIdentifier"], "MIT")
        self.assertTrue(desc["modelDownload"]["optIn"])
        self.assertTrue(desc["spikeOnly"])
        self.assertFalse(desc["implemented"])
        self.assertFalse(desc["materialCapabilities"]["claimsPbr"])
        self.assertEqual(desc["promptCapabilities"]["workflows"], ["image_only"])
        self.assertEqual(desc["resourceThresholds"]["vramMinGb"], 8.0)

        cpu_target = next(t for t in desc["targets"] if t["device"] == "cpu")
        self.assertEqual(cpu_target["validationStatus"], "unsupported")
        self.assertFalse(cpu_target["validated"])

    def test_rmbg_bypass_refuses_bria_models_and_unmasked_auto_mode(self) -> None:
        with self.assertRaises(ValueError):
            validate_rmbg_bypass({"background": "auto"})
        with self.assertRaises(ValueError):
            validate_rmbg_bypass({"background": "auto", "maskPath": "m.png", "backgroundRemovalModel": "briaai/RMBG-1.4"})
        with self.assertRaises(ValueError):
            validate_rmbg_bypass({"background": "auto", "maskPath": "m.png", "enableAutoMatting": True})

        validate_rmbg_bypass({"background": "auto", "maskPath": "mask.png"})
        validate_rmbg_bypass({"background": "keep"})

    def test_generate_refuses_cpu_and_mps_without_silent_fallback(self) -> None:
        for bad_device in ("", "cpu", "mps", "vulkan"):
            with self.assertRaises(ValueError):
                generate({"device": bad_device, "background": "keep"}, Path("."), lambda *_: None)

    def test_per_engine_venv_is_isolated(self) -> None:
        venv = per_engine_venv_dir(Path("/tmp/sculpt-rt"))
        self.assertEqual(venv, Path("/tmp/sculpt-rt") / TRIPOSG_SPEC["perEngineVenv"])
        self.assertIn("triposg", str(venv))


if __name__ == "__main__":
    unittest.main()
