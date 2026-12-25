"""Integration tests for tests/fixtures/ic_api — IC system API calls."""

import pytest
from .conftest import deploy_example, call_canister, call_canister_expect_trap, parse_candid_text, EXAMPLES_DIR
import os

EXAMPLE = "ic_api"
EXAMPLE_DIR = os.path.join(EXAMPLES_DIR, EXAMPLE)


@pytest.fixture(scope="module")
def canister(replica):
    ids = deploy_example(EXAMPLE)
    return ids[list(ids.keys())[0]]


def test_caller(canister):
    raw = call_canister(canister, "caller", example_dir=EXAMPLE_DIR)
    assert "principal" in raw.lower() or len(raw) > 5


def test_id(canister):
    raw = call_canister(canister, "id", example_dir=EXAMPLE_DIR)
    assert "principal" in raw.lower() or len(raw) > 5


def test_time(canister):
    result = parse_candid_text(call_canister(canister, "time", example_dir=EXAMPLE_DIR))
    assert isinstance(result, int) and result > 0


def test_canister_balance(canister):
    result = parse_candid_text(call_canister(canister, "canister_balance", example_dir=EXAMPLE_DIR))
    assert isinstance(result, int) and result > 0


def test_canister_balance128(canister):
    result = parse_candid_text(call_canister(canister, "canister_balance128", example_dir=EXAMPLE_DIR))
    assert isinstance(result, int) and result > 0


def test_trap(canister):
    err = call_canister_expect_trap(canister, "trap", '("here is the message")', example_dir=EXAMPLE_DIR)
    assert "here is the message" in err


def test_candid_encode_raises_for_text_it_cannot_read(canister):
    result = parse_candid_text(call_canister(canister, "candid_encode_unreadable", example_dir=EXAMPLE_DIR, update=True))
    assert result == "ValueError"


def test_is_controller_raises_for_an_argument_it_cannot_read(canister):
    result = parse_candid_text(call_canister(canister, "is_controller_unreadable", example_dir=EXAMPLE_DIR, update=True))
    assert result == "ValueError"


def test_msg_cycles_accept_raises_for_an_amount_that_is_not_an_int(canister):
    result = parse_candid_text(call_canister(canister, "msg_cycles_accept_unreadable", example_dir=EXAMPLE_DIR, update=True))
    assert result == "TypeError"


def test_trap_ends_the_message_whatever_it_is_given(canister):
    err = call_canister_expect_trap(canister, "trap_unreadable", example_dir=EXAMPLE_DIR)
    assert len(err) > 0
