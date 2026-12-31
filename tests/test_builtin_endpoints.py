"""Method metadata of the build: the built-in __shell__ / __browse__ that
__basilisk_features__ injects, and how a method's parameters are marked."""

import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

import pytest

from basilisk import build_wasm_binary_or_exit as build, wasm_manipulator
from basilisk.build_wasm_binary_or_exit import inject_builtin_endpoints

SOURCE = '''
from basilisk import StableBTreeMap, query, text

__basilisk_features__ = ["shell", "browse"]

users = StableBTreeMap[str, int](memory_id=0, max_key_size=100, max_value_size=100)

@query
def hello() -> text:
    return "hi"
'''


def _by_name(methods):
    return {m["name"]: m for m in methods}


def test_both_built_ins_are_controller_only():
    methods = [{"name": "hello", "method_type": "query", "params": [], "returns": "text"}]
    source = inject_builtin_endpoints(SOURCE, methods)
    by_name = _by_name(methods)
    assert by_name["__shell__"]["guard"] == "__basilisk_controller_guard__"
    assert by_name["__browse__"]["method_type"] == "query"
    assert by_name["__browse__"]["guard"] == "guard_against_non_controllers"
    assert "def __shell__" in source and "def __browse__" in source
    assert "guard" not in by_name["hello"]


def test_a_canister_defined_browse_is_left_alone():
    methods = [{"name": "__browse__", "method_type": "query",
                "params": [{"name": "query", "candid_type": "text"}], "returns": "text"}]
    source = inject_builtin_endpoints(SOURCE, methods)
    assert [m["name"] for m in methods].count("__browse__") == 1
    assert "guard" not in _by_name(methods)["__browse__"]
    assert "def __browse__" not in source


def test_nothing_is_injected_without_the_feature():
    methods = []
    source = inject_builtin_endpoints(SOURCE.replace('["shell", "browse"]', "[]"), methods)
    assert methods == [] and "__browse__" not in source


def _params(source, method="m"):
    methods, _, lifecycle = wasm_manipulator.extract_methods_from_python(source)
    return (_by_name(methods).get(method) or lifecycle[method])["params"]


@pytest.mark.parametrize("annotation", [
    "nat", "Opt[nat]", "Vec[nat8]", "basilisk.nat", '"Node"', "Tuple[Node, text]", "Shape", "Archive",
])
def test_a_parameter_with_a_candid_type_is_typed(annotation):
    source = f"""
class Node(Record):
    next: Opt["Node"]
class Shape(Variant):
    dot: null
    node: Node
@update
def m(x: {annotation}): pass
"""
    assert set(_params(source)[0]) == {"name", "candid_type"}


@pytest.mark.parametrize("annotation", [
    "", ": dict", ': "Unknown"', ": 5", ": Vec[Any]", ": Dict[text, nat]", ": nat | None", ": types.Unknown",
    ": Holder", ": Opt[Outer]", ": Cycle",
])
def test_a_parameter_that_candid_cannot_express_is_untyped(annotation):
    source = f"""
class Holder(Record):
    value: dict
class Outer(Record):
    holder: Holder
class Cycle(Record):
    back: "Back"
class Back(Record):
    cycle: Opt[Cycle]
    value: Vec[Dict[text, nat]]
@init
def init(x{annotation}): pass
@update
def m(known: nat, x{annotation}): pass
"""
    for method, index in (("m", 1), ("init", 0)):
        assert _params(source, method)[index]["untyped"] is True
    assert "untyped" not in _params(source)[0]


def test_a_field_or_a_case_named_like_an_untyped_type_changes_nothing():
    params = _params("""
class data(Record):
    value: dict
class Config(Record):
    data: nat
class Command(Variant):
    data: Config
    Other: null
@update
def m(a: Config, b: Command, c: data): pass
""")
    assert ["untyped" in p for p in params] == [False, False, True]


def test_a_default_is_marked():
    params = _params("@query\ndef m(a: nat, b: nat = 1, c: Opt[nat] = None): pass")
    assert ["has_default" in p for p in params] == [False, True, True]


def test_the_marks_follow_the_type_definitions_that_the_build_keeps(tmp_path, monkeypatch, capsys):
    (tmp_path / "src" / "one").mkdir(parents=True)
    (tmp_path / "src" / "two").mkdir()
    (tmp_path / "src" / "one" / "main.py").write_text("""
class Here(Record):
    there: There
class Both(Record):
    size: nat
@update
def m(a: There, b: Here, c: Both): pass
""")
    (tmp_path / "src" / "two" / "types.py").write_text("""
class There(Record):
    size: nat
class Both(Record):
    other: dict
""")
    built = {}
    monkeypatch.setattr(build, "find_template_wasm", lambda paths: "template.wasm")
    monkeypatch.setattr(build, "read_python_source", lambda paths: "")
    monkeypatch.setattr(wasm_manipulator, "manipulate_wasm",
                        lambda *args: built.update(methods=args[3], type_defs=args[4]))
    paths = {"py_entry_file": str(tmp_path / "src" / "one" / "main.py"),
             "canister": str(tmp_path / "out"), "did": str(tmp_path / "out" / "one.did")}
    build.build_with_template(paths, "one", {}, False)

    assert [p.get("untyped", False) for p in _by_name(built["methods"])["m"]["params"]] == [False, True, False]
    assert built["type_defs"]["Here"] == "record { there : text }"
    assert "'b' of m() accepts any type" in capsys.readouterr().out
