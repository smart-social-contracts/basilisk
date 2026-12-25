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
