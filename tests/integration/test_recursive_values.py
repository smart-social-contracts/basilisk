"""Integration tests for tests/fixtures/recursive_values — a recursive value keeps all its levels."""

import os

import pytest

from .conftest import EXAMPLES_DIR, call_canister, deploy_example, parse_candid_text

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
