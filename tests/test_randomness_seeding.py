"""raw_rand's bytes key the canister's cryptographic generator, and nothing else: read from the template's source."""

import os
import re

HERE = os.path.dirname(__file__)
PYTHON_INIT = os.path.join(HERE, "..", "basilisk", "compiler", "cpython_canister_template", "src", "python_init.rs")
POLYFILL = os.path.join(HERE, "..", "basilisk", "compiler", "ic-wasi-polyfill-patched", "src", "lib.rs")


def function(path, name):
    source = open(path).read()
    start = re.search(r"^(pub )?(unsafe )?(extern \"C\" )?fn " + name + r"\b", source, re.M).start()
    return source[start:source.index("\n}\n", start) + 2]


def code_lines(body):
    return [line.split("//")[0] for line in body.splitlines() if line.split("//")[0].strip()]


def test_the_key_reaches_init_seed_and_is_then_wiped():
    body = code_lines(function(PYTHON_INIT, "seed_randomness"))
    uses = [line.strip() for line in body if re.search(r"\bkey\b", line)]
    assert uses == ["fn seed_randomness(key: &mut [u8]) {", "ic_wasi_polyfill::init_seed(key);", "wipe(key);"]


def test_random_is_seeded_from_the_generator_without_the_key():
    body = "\n".join(code_lines(function(PYTHON_INIT, "seed_randomness")))
    assert 'run_code_string("import random; random.seed()")' in body
    assert "format!" not in body


def test_the_raw_reply_is_wiped():
    body = "\n".join(code_lines(function(PYTHON_INIT, "seed_randomness_soon")))
    assert "decode_one::<Vec<u8>>(&reply)" in body and "wipe(&mut reply);" in body
    assert "seed_randomness(&mut key)" in body


def test_the_polyfill_leaves_no_copy_of_the_seed():
    body = "\n".join(code_lines(function(POLYFILL, "raw_init_seed")))
    assert "StdRng::from_seed(seed_buf)" in body
    assert body.index("write_volatile") > body.index("StdRng::from_seed(seed_buf)")
