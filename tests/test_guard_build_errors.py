"""The build stops for a guard the canister cannot run, and keeps every guard it can."""

import pytest

from basilisk.wasm_manipulator import GuardError, extract_methods_from_python


def guards(source):
    methods, _types, lifecycle = extract_methods_from_python(source)
    return {m["name"]: m.get("guard") for m in methods}, lifecycle


def test_a_plain_name_is_kept():
    found, _ = guards(
        "from basilisk import query, update\n"
        "@query(guard=only_owner)\ndef a() -> str: ...\n"
        "@update(guard=only_owner)\ndef b() -> str: ...\n"
        "@query\ndef c() -> str: ...\n"
        "@update(guard=None)\ndef d() -> str: ...\n"
    )
    assert found == {"a": "only_owner", "b": "only_owner", "c": None, "d": None}


@pytest.mark.parametrize("guard", ["auth.only_owner", "require('admin')", "'only_owner'", "lambda: None"])
def test_a_guard_that_is_not_a_plain_name_stops_the_build(guard):
    with pytest.raises(GuardError, match=r"@update on b\(\): guard=.* is not run"):
        guards(f"@update(guard={guard})\ndef b() -> str: ...\n")


def test_a_guard_in_double_star_arguments_stops_the_build():
    with pytest.raises(GuardError, match=r"@query on a\(\): the build cannot see a guard inside \*\* arguments"):
        guards("@query(**options)\ndef a() -> str: ...\n")


@pytest.mark.parametrize("hook", ["inspect_message", "heartbeat", "pre_upgrade", "init", "post_upgrade"])
@pytest.mark.parametrize("guard", ["only_owner", "auth.only_owner"])
def test_a_guard_on_a_lifecycle_hook_stops_the_build(hook, guard):
    with pytest.raises(GuardError, match=rf"@{hook} on h\(\): a guard on @{hook} is never run"):
        guards(f"@{hook}(guard={guard})\ndef h(): ...\n")


def test_every_such_guard_is_named():
    with pytest.raises(GuardError) as e:
        guards(
            "@update(guard=auth.only_owner)\ndef a() -> str: ...\n"
            "@inspect_message(guard=only_owner)\ndef h(): ...\n"
        )
    assert str(e.value).count("\n") == 1 and "a()" in str(e.value) and "h()" in str(e.value)


def test_without_the_check_the_methods_are_still_read():
    methods, _types, _lifecycle = extract_methods_from_python(
        "@update(guard=auth.only_owner)\ndef a() -> str: ...\n", check_guards=False
    )
    assert [m["name"] for m in methods] == ["a"] and "guard" not in methods[0]


@pytest.mark.parametrize("source", [
    "class Api:\n    @update\n    def b(self) -> str: ...\n",
    "def make():\n    @update\n    def b() -> str: ...\n    return b\n",
])
def test_a_method_inside_a_class_or_function_stops_the_build(source):
    with pytest.raises(GuardError, match=r"@update on b\(\): a method or hook must be a function of the module"):
        guards(source)


def test_a_method_inside_a_module_level_block_is_kept():
    found, _ = guards(
        "try:\n    import x\nexcept ImportError:\n    pass\nelse:\n"
        "    if True:\n        @update(guard=only_owner)\n        def b() -> str: ...\n"
    )
    assert found == {"b": "only_owner"}


def test_a_hook_defined_twice_stops_the_build():
    with pytest.raises(GuardError, match=r"@init is defined more than once, on a\(\) and on b\(\)"):
        guards("@init\ndef a(): ...\n@init\ndef b(): ...\n")
