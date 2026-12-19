"""Unit tests for Relief Mode Apache-2.0 Small-only licence enforcement."""
from __future__ import annotations

import pytest

from sculpt_backend.relief import (
    ALLOWED_DEPTH_MODEL_ID,
    estimate_depth_preflight,
    validate_relief_model_id,
)


def test_relief_allows_only_depth_anything_v2_small_apache2() -> None:
    policy = validate_relief_model_id(ALLOWED_DEPTH_MODEL_ID)
    assert policy.license_id == "Apache-2.0"
    assert policy.commercial_allowed is True
    assert policy.offline_only is True


@pytest.mark.parametrize(
    "bad_id",
    [
        "depth-anything/Depth-Anything-V2-Base-hf",
        "depth-anything/Depth-Anything-V2-Large-hf",
        "depth-anything/Depth-Anything-V2-Giant",
        "some-org/arbitrary-depth-model",
    ],
)
def test_relief_refuses_non_commercial_and_unapproved_depth_models(bad_id: str) -> None:
    with pytest.raises(ValueError):
        validate_relief_model_id(bad_id)


def test_relief_preflight_bounds() -> None:
    info = estimate_depth_preflight(512, 512, 96)
    assert info["license"] == "Apache-2.0"
    assert info["estimatedTriangles"] > 0
    with pytest.raises(ValueError):
        estimate_depth_preflight(512, 512, 512)
