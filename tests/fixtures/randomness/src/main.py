import os
import random
import secrets

from basilisk import float64, query, text, update


try:
    AT_INSTALL = os.urandom(32).hex()
except NotImplementedError as e:
    AT_INSTALL = str(e)


@update
def random_number() -> float64:
    return random.random()


@query
def at_install() -> text:
    return AT_INSTALL


@update
def random_bytes() -> text:
    return os.urandom(32).hex() + " " + secrets.token_hex(32)
