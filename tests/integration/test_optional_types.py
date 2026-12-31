"""Integration tests for tests/fixtures/optional_types — optional/opt type handling."""

import pytest
from .conftest import deploy_example, call_canister, call_canister_expect_trap, EXAMPLES_DIR
import os

EXAMPLE = "optional_types"
EXAMPLE_DIR = os.path.join(EXAMPLES_DIR, EXAMPLE)


@pytest.fixture(scope="module")
def canister(replica):
    ids = deploy_example(EXAMPLE)
    return ids[list(ids.keys())[0]]


def test_get_html(canister):
    raw = call_canister(canister, "get_html", example_dir=EXAMPLE_DIR)
    assert "head" in raw


def test_get_head(canister):
    raw = call_canister(canister, "get_head", example_dir=EXAMPLE_DIR)
    assert "elements" in raw


def test_get_head_with_elements(canister):
    raw = call_canister(canister, "get_head_with_elements", example_dir=EXAMPLE_DIR)
    assert "elements" in raw and "0" in raw


def test_get_element_empty(canister):
    raw = call_canister(canister, "get_element", "(opt opt record { id = \"test\" })", example_dir=EXAMPLE_DIR)
    assert "test" in raw or "null" in raw


# Encoded by hand, so that the types are the caller's and not those of the interface.
NOTHING = "4449444c0000"
INT_MINUS_1 = "4449444c00017c7f"
TEXT = "4449444c0001710161"
# (record { size = 1 : nat; branches = vec {}; zzz = true }, 3 : nat)
TREE = "4449444c026d6f6c03bafbf3027ec1c1cee2047d9087bfd20c0002017d01010003"
# (record { size = 1 : int; branches = vec { record { size = 2 : int; branches = vec {} } } }, 3 : nat)
TREE_OF_INT = "4449444c046d6f6c02c1c1cee2047c9087bfd20c006d016c02c1c1cee2047c9087bfd20c0202037d0101020003"


@pytest.mark.parametrize("method, args, expected", [
    ("describe_tree", TREE, "1 None 0 3 None"),
    ("get_element", NOTHING, "null"),
    ("page_size", NOTHING, "10"),
    ("type_name", TEXT, "str"),
    ("type_name", INT_MINUS_1, "int"),
])
def test_an_argument_of_a_subtype_is_accepted(canister, method, args, expected):
    assert expected in call_canister(canister, method, args, args_format="hex")


@pytest.mark.parametrize("method, args, message", [
    ("page_size", INT_MINUS_1, "'limit' of 'page_size' must be nat"),
    ("describe_tree", TREE_OF_INT, "'tree' of 'describe_tree' must be Tree"),
    ("describe_tree", TEXT, "'tree' of 'describe_tree' must be Tree"),
])
def test_an_argument_of_another_type_is_refused(canister, method, args, message):
    assert message in call_canister_expect_trap(canister, method, args, args_format="hex")
