"""Integration tests for tests/fixtures/recursive_values — a recursive value keeps all its levels."""

import os

import pytest

from .conftest import EXAMPLES_DIR, call_canister, call_canister_expect_trap, deploy_example, parse_candid_text

EXAMPLE = "recursive_values"
EXAMPLE_DIR = os.path.join(EXAMPLES_DIR, EXAMPLE)


@pytest.fixture(scope="module")
def canister(replica):
    ids = deploy_example(EXAMPLE)
    return ids[list(ids.keys())[0]]


def node(levels):
    """Candid text of a Node nested `levels` records deep."""
    inner = "null"
    for _ in range(levels):
        record = f"record {{ child = {inner} }}"
        inner = f"opt {record}"
    return f"({record})"


@pytest.mark.parametrize("levels", [9, 17, 128])
def test_reply_keeps_every_level(canister, levels):
    reply = call_canister(canister, "echo_node", node(levels), example_dir=EXAMPLE_DIR)
    assert reply.count("record {") == levels


@pytest.mark.parametrize("levels", [9, 17, 128])
def test_outgoing_call_keeps_every_level(canister, levels):
    result = call_canister(canister, "levels_through_a_call", node(levels), example_dir=EXAMPLE_DIR)
    assert parse_candid_text(result) == levels


def test_nesting_past_the_limit_is_refused(canister):
    # 129 records nest 257 levels deep: record, opt, record, ...
    err = call_canister_expect_trap(canister, "echo_node", node(129), example_dir=EXAMPLE_DIR)
    assert "nests deeper than 256 levels" in err


def nested_opt_message(depth):
    """A Candid message of type `opt t` with t = opt t, `depth` levels deep, as blob text."""
    data = b"DIDL" + b"\x01\x6e\x00" + b"\x01\x00" + b"\x01" * depth + b"\x00"
    return '(blob "' + "".join(f"\\{b:02x}" for b in data) + '")'


def test_candid_decode_within_the_limit(canister):
    result = parse_candid_text(call_canister(canister, "candid_decode_error", nested_opt_message(256), example_dir=EXAMPLE_DIR))
    assert result == ""


def test_candid_decode_past_the_limit_raises(canister):
    result = parse_candid_text(call_canister(canister, "candid_decode_error", nested_opt_message(257), example_dir=EXAMPLE_DIR))
    assert "nests deeper than 256 levels" in result
