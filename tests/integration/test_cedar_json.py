"""Cedar JSON that a member may have shaped is answered, not a trap.

Deploys tests/fixtures/cedar_json, which needs the Cedar template: set
BASILISK_CEDAR_TEMPLATE_WASM to cpython_canister_template_cedar.wasm.
"""

import os

import pytest

from .conftest import deploy_example, call_canister

EXAMPLE_DIR = os.path.join(
    os.path.dirname(__file__), "..", "fixtures", "cedar_json"
)
CEDAR_TEMPLATE = os.environ.get("BASILISK_CEDAR_TEMPLATE_WASM")

pytestmark = pytest.mark.skipif(
    not CEDAR_TEMPLATE,
    reason="needs the Cedar template (BASILISK_CEDAR_TEMPLATE_WASM)",
)


@pytest.fixture(scope="module")
def canister(replica):
    previous = os.environ.get("BASILISK_TEMPLATE_WASM")
    os.environ["BASILISK_TEMPLATE_WASM"] = CEDAR_TEMPLATE
    try:
        canister_ids = deploy_example("cedar_json", replica)
    finally:
        if previous is None:
            del os.environ["BASILISK_TEMPLATE_WASM"]
        else:
            os.environ["BASILISK_TEMPLATE_WASM"] = previous
    return canister_ids["cedar_json"]


def test_odd_json_is_answered(canister):
    raw = call_canister(canister, "test_odd_json", example_dir=EXAMPLE_DIR)
    assert "FAIL" not in raw, raw
    for depth in (100, 200, 5000):
        assert f"PASS a context nested {depth} deep is answered" in raw, raw
        assert f"PASS entities nested {depth} deep are answered" in raw, raw
    assert "PASS the raw-value key is an ordinary key" in raw, raw
