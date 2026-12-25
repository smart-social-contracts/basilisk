"""Fixture canister for the Cedar module (_basilisk_cedar), built with the
Cedar template. A host passes Cedar JSON that can carry what its members
chose; whatever its shape, nested deeply or holding the key serde_json
reserves for raw values, the module answers with a decision or an error
and does not trap. A context deeper than serde_json's limit (128) is
refused; cedar-policy parses entity attributes without that limit and
decides them (a depth in the hundreds of thousands costs more than one
message may spend)."""

import json

import _basilisk_cedar as cedar

from basilisk import update, Vec

SCHEMA = """
entity User;
entity Doc { note?: String };
action "read" appliesTo { principal: [User], resource: [Doc], context: {} };
"""
POLICIES = 'permit (principal, action == Action::"read", resource);'
USER, READ, DOC = 'User::"u"', 'Action::"read"', 'Doc::"d"'
ENTITIES = json.dumps([{"uid": {"type": "Doc", "id": "d"}, "attrs": {},
                        "parents": []}])


def _nested(depth):
    text = "1"
    for _ in range(depth):
        text = '{"a": ' + text + "}"
    return text


def _answer(results, label, reply, *expected):
    """PASS when the reply is a JSON envelope holding one of the keys."""
    try:
        envelope = json.loads(reply)
    except ValueError:
        results.append(f"FAIL {label}: not JSON: {reply[:200]}")
        return
    results.append(f"PASS {label}" if any(k in envelope for k in expected)
                   else f"FAIL {label}: {reply[:200]}")


@update
def test_odd_json() -> Vec[str]:
    results = []
    _answer(results, "load", cedar.load(SCHEMA, POLICIES), "ok")
    _answer(results, "a plain request is decided",
            cedar.is_authorized(USER, READ, DOC, ENTITIES, "{}"), "decision")
    for depth in (100, 200, 5000):
        _answer(results, f"a context nested {depth} deep is answered",
                cedar.is_authorized(USER, READ, DOC, ENTITIES,
                                    _nested(depth)), "error")
        entities = json.dumps([{"uid": {"type": "Doc", "id": "d"},
                                "attrs": {}, "parents": []}])
        entities = entities.replace('"attrs": {}',
                                    '"attrs": {"note": ' + _nested(depth) + "}")
        _answer(results, f"entities nested {depth} deep are answered",
                cedar.is_authorized(USER, READ, DOC, entities, "{}"),
                "decision", "error")
    raw_key = json.dumps({"$serde_json::private::RawValue": "1,\"x\":2"})
    _answer(results, "the raw-value key is an ordinary key",
            cedar.is_authorized(USER, READ, DOC, ENTITIES, raw_key),
            "decision", "error")
    return results
