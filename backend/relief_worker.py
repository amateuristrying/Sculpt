"""Standalone offline relief-mode worker CLI (Apache-2.0 Depth Anything V2 Small gate).

Emits structured JSONL matching Sculpt's worker protocol contract without
downloading weights or substituting non-commercial Base/Large checkpoints.
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from sculpt_backend.relief import ALLOWED_DEPTH_MODEL_ID, validate_relief_model_id


def main() -> int:
    parser = argparse.ArgumentParser(description="Sculpt local relief worker")
    parser.add_argument("--request", required=True, type=Path)
    args = parser.parse_args()

    req = json.loads(args.request.read_text(encoding="utf-8"))
    model_id = str(req.get("modelId", ALLOWED_DEPTH_MODEL_ID))
    try:
        policy = validate_relief_model_id(model_id)
    except ValueError as exc:
        print(json.dumps({"protocol": 1, "type": "error", "message": str(exc)}), flush=True)
        return 1

    print(
        json.dumps(
            {
                "protocol": 1,
                "type": "error",
                "message": (
                    f"Optional {policy.model_id} ({policy.license_id}) local weights are not installed. "
                    "Use explicit 'luminance' height-from-image mode in Relief, or install the pinned Small weights locally."
                ),
            }
        ),
        flush=True,
    )
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
