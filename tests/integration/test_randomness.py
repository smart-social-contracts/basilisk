"""Integration tests for tests/fixtures/randomness — random number generation in canister."""

import json
import re
import time
import pytest
from .conftest import deploy_example, call_canister, parse_candid_text, EXAMPLES_DIR
import os

EXAMPLE = "randomness"
EXAMPLE_DIR = os.path.join(EXAMPLES_DIR, EXAMPLE)


@pytest.fixture(scope="module")
def canister(replica):
    ids = deploy_example(EXAMPLE)
    return ids[list(ids.keys())[0]]


def test_random_number(canister):
    raw = call_canister(canister, "random_number", example_dir=EXAMPLE_DIR)
    m = re.search(r'([\d.]+)', raw)
    assert m is not None
    val = float(m.group(1))
    assert 0 <= val <= 1


def test_random_number_is_different(canister):
    raw1 = call_canister(canister, "random_number", example_dir=EXAMPLE_DIR)
    raw2 = call_canister(canister, "random_number", example_dir=EXAMPLE_DIR)
    # Extremely unlikely to be identical
    assert raw1 != raw2


def call_once_seeded(canister, method):
    """The canister's generator is seeded from raw_rand a few rounds after install."""
    for _ in range(30):
        try:
            return call_canister(canister, method, example_dir=EXAMPLE_DIR, update=True)
        except RuntimeError as e:
            if "not available yet" not in str(e):
                raise
            time.sleep(1)
    raise AssertionError(f"{method}: the random generator was never seeded")


def test_urandom_raises_during_init(canister):
    raw = call_canister(canister, "get_urandom_during_init", example_dir=EXAMPLE_DIR)
    assert "RuntimeError" in raw


def test_urandom_draws_differ(canister):
    assert "true" in call_once_seeded(canister, "two_urandom_draws_differ")


def test_token_urlsafe_is_url_safe(canister):
    token = call_once_seeded(canister, "token_urlsafe").strip('()"')
    assert len(token) == 43 and re.fullmatch(r"[A-Za-z0-9_-]+", token)


def test_uuid4_is_a_version_4_uuid(canister):
    value = call_once_seeded(canister, "uuid4").strip('()"')
    assert re.fullmatch(r"[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}", value)


def test_system_random_is_a_float_in_range(canister):
    m = re.search(r"([\d.]+)", call_once_seeded(canister, "system_random"))
    assert m is not None and 0 <= float(m.group(1)) < 1


def test_nothing_random_is_handed_out_in_a_sandbox(canister):
    raw = call_once_seeded(canister, "randomness_in_a_sandbox")
    outcomes = json.loads(parse_candid_text(raw).encode().decode("unicode_escape"))
    assert outcomes and all(outcome.startswith("raised") for outcome in outcomes.values()), outcomes


def test_urandom_refuses_a_size_too_large(canister):
    assert "ValueError,OverflowError" in call_once_seeded(canister, "urandom_too_large")
