"""Unit tests for Sculpt-owned TripoSR ONNX contract and DirectML probes (`v1.3.5`)."""
from __future__ import annotations

import unittest

from sculpt_backend.triposr_onnx import (
    EXPORT_CONTRACT,
    REJECTED_COMMUNITY_REEXPORTS,
    probe_onnx_directml_host,
    select_execution_provider,
    validate_onnx_source_repo,
)


class TripoSROnnxTests(unittest.TestCase):
    def test_rejects_community_reexports_and_accepts_mit_upstream(self) -> None:
        for bad in REJECTED_COMMUNITY_REEXPORTS:
            with self.assertRaises(ValueError):
                validate_onnx_source_repo(bad)
        with self.assertRaises(ValueError):
            validate_onnx_source_repo("random-user/triposr-onnx")

        validate_onnx_source_repo("stabilityai/TripoSR")
        validate_onnx_source_repo("sculpt-local-export")
        self.assertFalse(EXPORT_CONTRACT["claimsPbr"])
        self.assertEqual(EXPORT_CONTRACT["marchingCubesLocation"], "host_side")

    def test_never_silently_downgrades_directml_to_cpu(self) -> None:
        with self.assertRaises(RuntimeError):
            select_execution_provider(["CPUExecutionProvider"], requested="directml", allow_cpu_fallback=False)
        self.assertEqual(
            select_execution_provider(["CPUExecutionProvider"], requested="directml", allow_cpu_fallback=True),
            "CPUExecutionProvider",
        )
        self.assertEqual(
            select_execution_provider(["DmlExecutionProvider", "CPUExecutionProvider"], requested="directml"),
            "DmlExecutionProvider",
        )
        with self.assertRaises(ValueError):
            select_execution_provider(["CPUExecutionProvider"], requested="cpu", allow_cpu_fallback=False)

    def test_host_probe_reports_truthful_fields(self) -> None:
        report = probe_onnx_directml_host()
        self.assertIn("status", report)
        self.assertIn("availableProviders", report)
        self.assertFalse(report["winArm64DirectmlWheelAvailable"])
        if report["hostMachine"].lower() in {"arm64", "aarch64"} and report["platform"] == "win32":
            self.assertEqual(report["status"], "blocked_missing_win_arm64_wheel")


if __name__ == "__main__":
    unittest.main()
