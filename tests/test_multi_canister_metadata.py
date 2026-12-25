"""In a src/ tree of several canisters, a canister's methods and hooks come from its own directory."""

import os

from basilisk.build_wasm_binary_or_exit import entry_canister_metadata


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(text)


def tree(tmp_path):
    src = tmp_path / "src"
    write(str(src / "a" / "main.py"),
          "from basilisk import update, query\n"
          "from b.types import Account\n"
          "def only_owner():\n    return {'Ok': None}\n"
          "if True:\n"
          "    @update(guard=only_owner)\n"
          "    def set_config(value: str) -> str: ...\n"
          "@query\n"
          "def owner_of(account: Account) -> str: ...\n")
    write(str(src / "b" / "types.py"),
          "from basilisk import Record\n"
          "class Account(Record):\n    owner: str\n")
    write(str(src / "b" / "main.py"),
          "from basilisk import query, heartbeat\n"
          "@query\n"
          "def set_config(value: int) -> int: ...\n"
          "@heartbeat\n"
          "def beat(): ...\n")
    return str(src / "a" / "main.py")


def test_a_method_keeps_its_own_guard_and_kind(tmp_path):
    entry = tree(tmp_path)
    methods, _types, _hooks = entry_canister_metadata(entry, open(entry).read())
    m = {m["name"]: m for m in methods}["set_config"]
    assert (m["method_type"], m.get("guard"), m["params"][0]["candid_type"]) == ("update", "only_owner", "text")


def test_types_of_another_canister_still_resolve(tmp_path):
    entry = tree(tmp_path)
    methods, types, _hooks = entry_canister_metadata(entry, open(entry).read())
    m = {m["name"]: m for m in methods}["owner_of"]
    assert m["params"][0]["candid_type"] == "Account" and "Account" in types


def test_hooks_come_from_the_canister_alone(tmp_path):
    entry = tree(tmp_path)
    methods, _types, hooks = entry_canister_metadata(entry, open(entry).read())
    assert hooks == {} and sorted(m["name"] for m in methods) == ["owner_of", "set_config"]
