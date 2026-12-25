import json
import os
import random
import secrets
import uuid

from basilisk import float64, init, query, text, update, void

# What os.urandom did during init, before raw_rand has seeded the generator.
urandom_during_init = ""


@init
def init_() -> void:
    global urandom_during_init
    try:
        os.urandom(1)
        urandom_during_init = "returned bytes"
    except RuntimeError:
        urandom_during_init = "RuntimeError"


@query
def get_urandom_during_init() -> text:
    return urandom_during_init


@update
def random_number() -> float64:
    return random.random()


@update
def two_urandom_draws_differ() -> bool:
    first, second = os.urandom(32), os.urandom(32)
    return len(first) == 32 and first != second


@update
def token_urlsafe() -> text:
    return secrets.token_urlsafe(32)


@update
def uuid4() -> text:
    return str(uuid.uuid4())


@update
def system_random() -> float64:
    return random.SystemRandom().random()


# In a sandbox there is no canister generator. Each attempt reports what it
# gave or what it raised, so the test can see that nothing hands out a stub
# or fixed bytes in place of random ones.
_SANDBOX_PROBE = """
def probe():
    out = {}

    def attempt(label, action):
        try:
            out[label] = repr(action())
        except BaseException as e:
            out[label] = "raised " + type(e).__name__

    def imported(name):
        return __import__(name).__name__

    attempt("import random", lambda: imported("random"))
    attempt("random.Random().random()", lambda: __import__("random").Random().random())
    attempt("import uuid", lambda: imported("uuid"))
    attempt("uuid.uuid4()", lambda: str(__import__("uuid").uuid4()))
    attempt("secrets.token_hex(4)", lambda: __import__("secrets").token_hex(4))
    attempt("os.urandom(4)", lambda: __import__("os").urandom(4))
    attempt("import _random", lambda: imported("_random"))
    attempt("posix.urandom(4)", lambda: __import__("posix").urandom(4))
    return out
"""


@update
def randomness_in_a_sandbox() -> text:
    import _basilisk_sandbox as sb

    content_hash = sb.sha256(_SANDBOX_PROBE)
    sb.approve_hash(content_hash)
    handle = sb.spawn_subinterpreter(_SANDBOX_PROBE, content_hash)
    try:
        return json.dumps(sb.call_in_subinterpreter(handle, "probe", {}), sort_keys=True)
    finally:
        sb.close_subinterpreter(handle)


@update
def urandom_too_large() -> text:
    """What os.urandom raises for more than it gives at a time, and for more than the address space."""
    raised = []
    for n in (100 * 2**20, 2**40):
        try:
            os.urandom(n)
            raised.append("returned")
        except Exception as e:
            raised.append(type(e).__name__)
    return ",".join(raised)
