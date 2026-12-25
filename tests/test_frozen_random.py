"""The canister's frozen random, secrets and uuid: where their bytes come from, and how random is seeded."""

import ast
import builtins
import os
import random
import string
import types

import pytest

PREAMBLE = os.path.join(os.path.dirname(__file__), "..", "basilisk", "frozen_stdlib_preamble.py")


class Generator:
    """Stands in for the canister's cryptographic generator (_basilisk_ic.random_bytes)."""

    def __init__(self):
        self.seeded = True
        self.drawn = 0

    def __call__(self, n):
        if not self.seeded:
            raise RuntimeError("random bytes are not available yet")
        self.drawn += n
        return os.urandom(n)


@pytest.fixture
def frozen():
    """The modules the preamble registers when the canister has none, drawing from a stand-in generator."""
    tree = ast.parse(open(PREAMBLE).read())
    wanted = {"_register_random", "_register_secrets", "_register_uuid"}
    functions = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name in wanted]
    fake_sys = types.ModuleType("fake_sys")
    fake_sys.modules = {}
    generator = Generator()
    namespace = {"_sys": fake_sys, "_builtins": builtins, "_canister_random_bytes": generator}
    exec(compile(ast.Module(body=functions, type_ignores=[]), PREAMBLE, "exec"), namespace)
    for name in sorted(wanted):
        namespace[name]()
    generator.drawn = 0  # the module's own Random() drew its seed
    return types.SimpleNamespace(generator=generator, **fake_sys.modules)


@pytest.mark.parametrize("seed", [0, 1, 2**32 + 5, 2**256 - 1, -7, b"seed bytes", "text"])
def test_seed_uses_the_whole_seed_as_cpython_does(frozen, seed):
    ours, cpython = frozen.random.Random(seed), random.Random(seed if not isinstance(seed, (bytes, str)) else
                                                                 int.from_bytes(seed if isinstance(seed, bytes) else seed.encode(), "big"))
    assert [ours.random() for _ in range(5)] == [cpython.random() for _ in range(5)]


def test_seeds_that_differ_above_32_bits_differ(frozen):
    assert frozen.random.Random(2**200 + 1).random() != frozen.random.Random(1).random()


def test_seed_without_argument_draws_from_the_generator(frozen):
    frozen.random.Random()
    assert frozen.generator.drawn == 32


def test_seed_without_argument_before_the_generator_is_seeded_is_zero(frozen):
    frozen.generator.seeded = False
    assert frozen.random.Random().random() == frozen.random.Random(0).random()


def test_secrets_draw_from_the_generator(frozen):
    assert len(frozen.secrets.token_bytes(16)) == 16 and frozen.generator.drawn == 16
    assert len(frozen.secrets.token_hex(8)) == 16


def test_token_urlsafe_is_url_safe(frozen):
    allowed = set(string.ascii_letters + string.digits + "-_")
    assert all(set(frozen.secrets.token_urlsafe(48)) <= allowed for _ in range(50))


def test_uuid4_draws_from_the_generator(frozen):
    value = frozen.uuid.uuid4()
    assert frozen.generator.drawn == 16
    assert (value.int >> 76) & 0xF == 4 and (value.int >> 62) & 0x3 == 0x2


def test_system_random_draws_from_the_generator(frozen):
    system = frozen.random.SystemRandom()
    assert 0.0 <= system.random() < 1.0 and frozen.generator.drawn == 7
    assert 0 <= system.randint(1, 6) - 1 < 6


@pytest.mark.parametrize("draw", [
    lambda m: m.secrets.token_bytes(32),
    lambda m: m.secrets.token_hex(),
    lambda m: m.uuid.uuid4(),
    lambda m: m.random.SystemRandom().random(),
])
def test_nothing_is_drawn_before_the_generator_is_seeded(frozen, draw):
    frozen.generator.seeded = False
    with pytest.raises(RuntimeError):
        draw(frozen)


@pytest.mark.parametrize("token", ["token_bytes", "token_hex", "token_urlsafe"])
def test_secrets_take_none_as_the_default_size(frozen, token):
    getattr(frozen.secrets, token)(None)
    assert frozen.generator.drawn == 32


def test_urandom_refuses_a_negative_size():
    tree = ast.parse(open(PREAMBLE).read())
    function = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "_canister_random_bytes")
    namespace = {}
    exec(compile(ast.Module(body=[function], type_ignores=[]), PREAMBLE, "exec"), namespace)
    with pytest.raises(ValueError):
        namespace["_canister_random_bytes"](-1)
