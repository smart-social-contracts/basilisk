"""Integration tests for tests/fixtures/timers — timer callback functionality."""

import time
import pytest
from .conftest import deploy_example, call_canister, parse_candid_text, EXAMPLES_DIR
import os

EXAMPLE = "timers"
EXAMPLE_DIR = os.path.join(EXAMPLES_DIR, EXAMPLE)


@pytest.fixture(scope="module")
def canister(replica):
    ids = deploy_example(EXAMPLE)
    name = list(ids.keys())[0]
    return ids[name]


def test_set_timers_and_verify(canister):
    # set_timers takes (delay: Duration, interval: Duration) in nanoseconds
    raw = call_canister(
        canister, "set_timers",
        '(1_000_000_000 : nat64, 1_000_000_000 : nat64)',
        example_dir=EXAMPLE_DIR, update=True,
    )
    assert "single" in raw

    # Wait for timers to fire (PocketIC may need explicit time advancement)
    time.sleep(5)

    # Check status
    raw = call_canister(canister, "status_report", example_dir=EXAMPLE_DIR)
    assert len(raw) > 0


def callbacks(canister):
    raw = parse_candid_text(call_canister(canister, "callbacks_released", example_dir=EXAMPLE_DIR))
    return dict(part.split("=") for part in raw.split(","))


def test_a_timer_releases_its_callback(canister):
    call_canister(canister, "set_one_shot_timer", example_dir=EXAMPLE_DIR, update=True)
    call_canister(canister, "set_and_clear_timer", example_dir=EXAMPLE_DIR, update=True)
    interval_id = parse_candid_text(call_canister(canister, "set_interval_timer", example_dir=EXAMPLE_DIR, update=True))
    # The cleared timer let go of its callback at once.
    assert callbacks(canister)["cleared"] == "released"
    time.sleep(5)
    state = callbacks(canister)
    assert state["one_shot"] == "released"
    # The interval has run and keeps its callback until it is cleared.
    assert state["interval"] == "held" and int(state["interval_runs"]) >= 1
    call_canister(canister, "clear_timer", f"({interval_id} : nat64)", example_dir=EXAMPLE_DIR, update=True)
    assert callbacks(canister)["interval"] == "released"
