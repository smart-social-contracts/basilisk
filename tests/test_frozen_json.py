"""The canister's frozen json module reads escapes as CPython's json does."""

import ast
import json
import os
import types

import pytest

PREAMBLE = os.path.join(os.path.dirname(__file__), "..", "basilisk", "frozen_stdlib_preamble.py")


@pytest.fixture(scope="module")
def frozen_json():
    """The json module the preamble registers when the canister has none."""
    tree = ast.parse(open(PREAMBLE).read())
    register = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "_register_json")
    fake_sys = types.ModuleType("fake_sys")
    fake_sys.modules = {}
    namespace = {"_sys": fake_sys}
    exec(compile(ast.Module(body=[register], type_ignores=[]), PREAMBLE, "exec"), namespace)
    namespace["_register_json"]()
    return fake_sys.modules["json"]


@pytest.mark.parametrize("text", [
    r'"\ud83d\ude00"',          # a surrogate pair: one character
    r'{"\ud83d\ude00": 1}',     # the same as a key
    r'"a\ud83d\ude00b\u00e9"',
    r'"\ud83d"',                # a lone high surrogate stays
    r'"\ude00"',                # a lone low surrogate stays
    r'"\ud83d\u0041"',          # a high surrogate before a character that is not its pair
    r'"\ud83d\ud83d\ude00"',    # a lone one, then a pair
])
def test_escapes_read_as_cpython_reads_them(frozen_json, text):
    assert frozen_json.loads(text) == json.loads(text)


def test_a_pair_is_one_character(frozen_json):
    assert len(frozen_json.loads(r'"\ud83d\ude00"')) == 1


@pytest.mark.parametrize("text", [r'"\u0x41"', r'"\u12"', r'"\u 123"', r'"\ud83d\uzzzz"'])
def test_an_escape_without_four_hex_digits_is_an_error(frozen_json, text):
    with pytest.raises(ValueError):
        frozen_json.loads(text)
    with pytest.raises(ValueError):
        json.loads(text)
