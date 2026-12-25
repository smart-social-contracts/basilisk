"""Integration tests for tests/fixtures/principal — Principal type handling."""

import pytest
from .conftest import deploy_example, call_canister, call_canister_expect_trap, parse_candid_text, EXAMPLES_DIR
import os

EXAMPLE = "principal"
EXAMPLE_DIR = os.path.join(EXAMPLES_DIR, EXAMPLE)


@pytest.fixture(scope="module")
def canister(replica):
    ids = deploy_example(EXAMPLE)
    return ids[list(ids.keys())[0]]


def test_principal_return_type(canister):
    raw = call_canister(canister, "principal_return_type", example_dir=EXAMPLE_DIR)
    assert "aaaaa-aa" in raw


def test_principal_param(canister):
    raw = call_canister(canister, "principal_param", '(principal "aaaaa-aa")', example_dir=EXAMPLE_DIR)
    assert "aaaaa-aa" in raw


def test_principal_in_record(canister):
    raw = call_canister(canister, "principal_in_record", example_dir=EXAMPLE_DIR)
    assert "aaaaa-aa" in raw and "lastmjs" in raw


def test_principal_in_variant(canister):
    raw = call_canister(canister, "principal_in_variant", example_dir=EXAMPLE_DIR)
    assert "WaitingOn" in raw and "aaaaa-aa" in raw


def test_principal_from_text(canister):
    raw = call_canister(canister, "principal_from_text", '("aaaaa-aa")', example_dir=EXAMPLE_DIR)
    assert "aaaaa-aa" in raw


def test_principal_to_text(canister):
    raw = call_canister(canister, "principal_to_text", '(principal "aaaaa-aa")', example_dir=EXAMPLE_DIR)
    assert "aaaaa-aa" in raw


def test_principal_to_blob(canister):
    raw = call_canister(canister, "principal_to_blob", '(principal "aaaaa-aa")', example_dir=EXAMPLE_DIR)
    assert "blob" in raw


def test_principal_from_blob(canister):
    raw = call_canister(canister, "principal_from_blob", '(blob "\\00\\00\\00\\00\\00\\00\\00\\00\\01\\01")', example_dir=EXAMPLE_DIR)
    assert "aaaaa-aa" in raw


def _candid_text(text):
    return '("' + text.replace("\\", "\\\\").replace('"', '\\"') + '")'


def _from_text(canister, text):
    return parse_candid_text(call_canister(canister, "principal_from_text_checked", _candid_text(text), example_dir=EXAMPLE_DIR))


def _text_of_bytes(raw):
    import zlib, base64
    blob = (zlib.crc32(raw) & 0xFFFFFFFF).to_bytes(4, "big") + raw
    s = base64.b32encode(blob).decode().lower().rstrip("=")
    return "-".join(s[i:i + 5] for i in range(0, len(s), 5))


@pytest.mark.parametrize("text", ["2vxsx-fae", "aaaaa-aa", _text_of_bytes(bytes(range(1, 30)))])
def test_principal_from_text_takes_canonical_text(canister, text):
    assert _from_text(canister, text) == text


@pytest.mark.parametrize("text,reason", [
    (_text_of_bytes(bytes(range(1, 31))), "longer than 63 characters"),
    ("bw6ia-hibai-bq", "wrong checksum"),
    ("2VXSX-FAE", "only lowercase letters"),
    ("2vxsxfae", "not in canonical form"),
    ("2vxs-xfae", "not in canonical form"),
    (" 2vxsx-fae", "only lowercase letters"),
    ("2vxsx-fae ", "only lowercase letters"),
    ("", "empty"),
])
def test_principal_from_text_refuses_other_text(canister, text, reason):
    result = _from_text(canister, text)
    assert result.startswith("ValueError: invalid principal text") and reason in result


def test_principal_from_text_takes_only_str(canister):
    assert parse_candid_text(call_canister(canister, "principal_from_text_not_str", example_dir=EXAMPLE_DIR)) == "TypeError"


def test_principal_from_str_keeps_any_text(canister):
    raw = call_canister(canister, "principal_from_str_text", '("2VXSX-FAE")', example_dir=EXAMPLE_DIR)
    assert parse_candid_text(raw) == "2VXSX-FAE"


@pytest.mark.parametrize("text,result", [
    ("2vxsx-fae", "sent whole"),
    ("2VXSX-FAE", "sent whole"),
    ('aaaaa-aa"', "refused"),
    ("2vxsxfae", "refused"),
    ("aaaaaaa", "refused"),
])
def test_call_text_writes_only_canonical_principals(canister, text, result):
    assert parse_candid_text(call_canister(canister, "text_path_principal", _candid_text(text), example_dir=EXAMPLE_DIR)) == result


def test_call_text_refuses_a_principal_of_30_bytes(canister):
    assert parse_candid_text(call_canister(canister, "text_path_principal_of_30_bytes", example_dir=EXAMPLE_DIR)) == "refused"


@pytest.mark.parametrize("method", ["icrc1_transfer", "a, b", 'a"b\\c'])
def test_call_text_writes_a_method_name_as_one_text(canister, method):
    assert parse_candid_text(call_canister(canister, "text_path_func", _candid_text(method), example_dir=EXAMPLE_DIR)) == "sent whole"


@pytest.mark.parametrize("name", ["to", "type", "a; b"])
def test_call_text_writes_a_field_name_as_one_label(canister, name):
    assert parse_candid_text(call_canister(canister, "text_path_record_field", _candid_text(name), example_dir=EXAMPLE_DIR)) == "sent whole"


def test_call_with_a_canonical_principal_is_sent(canister):
    raw = call_canister(canister, "call_with_principal_text", '("2vxsx-fae")', example_dir=EXAMPLE_DIR, update=True)
    assert parse_candid_text(raw) == "called"


def test_call_with_principal_text_in_capitals_is_sent(canister):
    raw = call_canister(canister, "call_with_principal_text", '("2VXSX-FAE")', example_dir=EXAMPLE_DIR, update=True)
    assert parse_candid_text(raw) == "called"


def test_call_with_other_principal_text_is_refused(canister):
    err = call_canister_expect_trap(canister, "call_with_principal_text", '("2vxsxfae")', example_dir=EXAMPLE_DIR)
    assert "Failed to encode the call's arguments to Candid" in err
