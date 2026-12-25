"""Integration tests for tests/fixtures/primitive_types — all Candid primitive types."""

import pytest
from .conftest import deploy_example, call_canister, call_canister_bytes, call_canister_expect_trap, parse_candid_text, EXAMPLES_DIR
import os
import math

EXAMPLE = "primitive_types"
EXAMPLE_DIR = os.path.join(EXAMPLES_DIR, EXAMPLE)


@pytest.fixture(scope="module")
def canister(replica):
    ids = deploy_example(EXAMPLE)
    return ids[list(ids.keys())[0]]


def test_get_string(canister):
    result = parse_candid_text(call_canister(canister, "get_string", example_dir=EXAMPLE_DIR))
    assert result == "string"


def test_print_string(canister):
    result = parse_candid_text(call_canister(canister, "print_string", '("hello")', example_dir=EXAMPLE_DIR))
    assert result == "hello"


def test_get_text(canister):
    result = parse_candid_text(call_canister(canister, "get_text", example_dir=EXAMPLE_DIR))
    assert result == "text"


def test_print_text(canister):
    result = parse_candid_text(call_canister(canister, "print_text", '("hello")', example_dir=EXAMPLE_DIR))
    assert result == "hello"


def test_text_with_nul_comes_back_whole(canister):
    result = parse_candid_text(call_canister(canister, "print_text", '("a\\00b")', example_dir=EXAMPLE_DIR))
    # The reply escapes the NUL character; what matters is that the text after it is still there.
    assert result.startswith("a\\") and result.endswith("b")


@pytest.mark.xfail(reason="icp-cli PocketIC returns -1 for large int; under investigation")
def test_get_int(canister):
    result = parse_candid_text(call_canister(canister, "get_int", example_dir=EXAMPLE_DIR))
    assert result == 170_141_183_460_469_231_731_687_303_715_884_105_727


def test_print_int(canister):
    result = parse_candid_text(call_canister(canister, "print_int", "(42 : int)", example_dir=EXAMPLE_DIR))
    assert result == 42


def test_get_int64(canister):
    result = parse_candid_text(call_canister(canister, "get_int64", example_dir=EXAMPLE_DIR))
    assert result == 9_223_372_036_854_775_807


def test_get_int32(canister):
    result = parse_candid_text(call_canister(canister, "get_int32", example_dir=EXAMPLE_DIR))
    assert result == 2_147_483_647


def test_get_int16(canister):
    result = parse_candid_text(call_canister(canister, "get_int16", example_dir=EXAMPLE_DIR))
    assert result == 32_767


def test_get_int8(canister):
    result = parse_candid_text(call_canister(canister, "get_int8", example_dir=EXAMPLE_DIR))
    assert result == 127


def test_get_nat(canister):
    result = parse_candid_text(call_canister(canister, "get_nat", example_dir=EXAMPLE_DIR))
    assert result == 340_282_366_920_938_463_463_374_607_431_768_211_455


def test_get_nat64(canister):
    result = parse_candid_text(call_canister(canister, "get_nat64", example_dir=EXAMPLE_DIR))
    assert result == 18_446_744_073_709_551_615


def test_get_nat32(canister):
    result = parse_candid_text(call_canister(canister, "get_nat32", example_dir=EXAMPLE_DIR))
    assert result == 4_294_967_295


def test_get_nat16(canister):
    result = parse_candid_text(call_canister(canister, "get_nat16", example_dir=EXAMPLE_DIR))
    assert result == 65_535


def test_get_nat8(canister):
    result = parse_candid_text(call_canister(canister, "get_nat8", example_dir=EXAMPLE_DIR))
    assert result == 255


def test_get_float64(canister):
    raw = call_canister(canister, "get_float64", example_dir=EXAMPLE_DIR)
    # icp-cli outputs floats as e.g. (2.718281828459045 : float64)
    import re
    m = re.search(r'([\d.]+(?:e[+-]?\d+)?)\s*:\s*float64', raw)
    assert m is not None
    val = float(m.group(1))
    assert abs(val - math.e) < 0.0001


def test_get_float32(canister):
    raw = call_canister(canister, "get_float32", example_dir=EXAMPLE_DIR)
    import re
    m = re.search(r'([\d.]+(?:e[+-]?\d+)?)\s*:\s*float32', raw)
    assert m is not None
    val = float(m.group(1))
    assert abs(val - math.pi) < 0.001


def test_get_bool(canister):
    result = parse_candid_text(call_canister(canister, "get_bool", example_dir=EXAMPLE_DIR))
    assert result is True


def test_print_bool(canister):
    result = parse_candid_text(call_canister(canister, "print_bool", "(false)", example_dir=EXAMPLE_DIR))
    assert result is False


def test_get_principal(canister):
    raw = call_canister(canister, "get_principal", example_dir=EXAMPLE_DIR)
    assert "rrkah-fqaaa-aaaaa-aaaaq-cai" in raw


def test_get_null(canister):
    raw = call_canister(canister, "get_null", example_dir=EXAMPLE_DIR)
    assert "null" in raw


def test_get_reserved(canister):
    raw = call_canister(canister, "get_reserved", example_dir=EXAMPLE_DIR)
    assert "null" in raw or raw.strip() == "(null)"


def test_nat8_result_in_range(canister):
    result = parse_candid_text(call_canister(canister, "nat8_from_nat16", "(255 : nat16)", example_dir=EXAMPLE_DIR))
    assert result == 255


def test_nat8_result_out_of_range_is_an_error(canister):
    err = call_canister_expect_trap(canister, "nat8_from_nat16", "(256 : nat16)", example_dir=EXAMPLE_DIR)
    assert "out of range" in err


def nulls(n):
    return "(vec { " + "; ".join(["null"] * n) + " })"


def test_a_small_message_may_ask_for_little(canister):
    # 2,000 nulls take 11 bytes and about 8,000 decoding units, within the 10,000 a small message may use.
    result = parse_candid_text(call_canister(canister, "count_nulls", nulls(2_000), example_dir=EXAMPLE_DIR))
    assert result == 2_000


def test_a_small_message_may_not_ask_for_much(canister):
    # 10,000 nulls take 11 bytes too, but about 40,000 units.
    err = call_canister_expect_trap(canister, "count_nulls", nulls(10_000), example_dir=EXAMPLE_DIR)
    assert "exceeds the limit" in err


def test_a_nat_of_4300_digits_comes_back_whole(canister):
    n = int("9" * 4300)  # Python's own limit on digits, and 2,041 bytes on the wire
    result = parse_candid_text(call_canister(canister, "print_nat", f"({n} : nat)", example_dir=EXAMPLE_DIR))
    assert result == n


def test_an_int_of_4300_digits_comes_back_whole(canister):
    n = -int("9" * 4300)
    result = parse_candid_text(call_canister(canister, "print_int", f"({n} : int)", example_dir=EXAMPLE_DIR))
    assert result == n


def test_a_nat_longer_than_2048_bytes_is_refused(canister):
    digits = "9" * 4400  # 2,089 bytes on the wire
    err = call_canister_expect_trap(canister, "print_nat", f"({digits} : nat)", example_dir=EXAMPLE_DIR)
    assert "longer than 2048 bytes" in err


def vec_of_long_nats(count):
    """A Candid vec nat of `count` nats of 2,041 bytes each (4,300 digits or fewer)."""
    long_nat = b"\xff" * 2040 + b"\x01"
    return b"DIDL\x01\x6d\x7d\x01\x00" + bytes([count]) + long_nat * count


def test_long_nats_within_their_shared_budget_pass(canister):
    ok, out = call_canister_bytes(canister, "count_nats", vec_of_long_nats(32), example_dir=EXAMPLE_DIR)
    assert ok and parse_candid_text(out) == 32


def test_long_nats_beyond_their_shared_budget_are_refused(canister):
    # 33 such nats take 67,353 bytes together, more than 64 KiB.
    ok, out = call_canister_bytes(canister, "count_nats", vec_of_long_nats(33), example_dir=EXAMPLE_DIR)
    assert not ok and "more than 65536 bytes together" in out


def test_a_result_that_does_not_fit_is_named_by_type_not_shown(canister):
    err = call_canister_expect_trap(canister, "profiles_with_one_that_does_not_fit", example_dir=EXAMPLE_DIR)
    assert "out of range for nat8" in err and "result type list" in err
    assert "example.com" not in err and "alice" not in err and "300" not in err


def test_a_variant_that_is_not_one_is_named_by_type_not_shown(canister):
    err = call_canister_expect_trap(canister, "answer_that_is_not_a_variant", example_dir=EXAMPLE_DIR)
    assert "Variant value is not a dict" in err and "kept private" not in err
