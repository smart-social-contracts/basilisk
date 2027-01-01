"""Integration tests for tests/fixtures/message_limits: what the canister pays for, by caller."""

import os
import re
import subprocess
import time

import pytest

from .conftest import EXAMPLES_DIR, call_canister, deploy_example

EXAMPLE = "message_limits"
EXAMPLE_DIR = os.path.join(EXAMPLES_DIR, EXAMPLE)
STRANGER = "_ci_message_limits_stranger"


def icp(*args):
    return subprocess.run(["icp", *args], cwd=EXAMPLE_DIR, capture_output=True, text=True, timeout=120)


@pytest.fixture(scope="module")
def canister(replica):
    icp("identity", "new", STRANGER, "--storage", "plaintext")
    yield deploy_example(EXAMPLE)[EXAMPLE]
    icp("identity", "delete", STRANGER)


STATUS = 2_500_000


def cycles():
    status = icp("canister", "status", EXAMPLE)
    return int(re.search(r"Cycles: ([\d_]+)", status.stdout)[1].replace("_", ""))


def stranger(method, args="()"):
    answer = icp("canister", "call", EXAMPLE, method, args, "--identity", STRANGER)
    return answer.stdout if answer.returncode == 0 else "refused: " + answer.stderr


def counted():
    answer = icp("canister", "call", EXAMPLE, "counted", "()", "--query").stdout
    return [int(number) for number in re.search(r'"(.*)"', answer)[1].split()]


@pytest.mark.parametrize("method, args, why", [
    ("add_member", '("x")', "Only controllers may call add_member."),
    ("member_work", "(10 : nat64)", "You may not call member_work."),
    ("join", '("wrong", "Ann")', "You may not call join."),
    ("join", f'("open sesame", "{"A" * 200}")', "join takes at most 100 bytes."),
])
def test_a_refused_message_costs_nothing(canister, method, args, why):
    before = cycles()
    assert why in stranger(method, args)
    assert before - cycles() < STATUS


def test_who_is_let_in_is_answered(canister):
    assert "welcome Ann" in stranger("join", '("open sesame", "Ann")')
    assert "285" in stranger("open_work", "(10 : nat64)")
    assert "285" in call_canister(canister, "member_work", "(10 : nat64)", example_dir=EXAMPLE_DIR)


@pytest.mark.parametrize("method, args, answer", [
    ("open_work", "(1_000_000 : nat64)", "333332833333500000"),
    ("open_call", '(principal "aaaaa-aa", "raw_rand", 0 : nat64)', "answered"),
    ("open_timer", "(1_000_000 : nat64)", "set"),
    ("open_notify", '(principal "aaaaa-aa", "raw_rand", 0 : nat64)', "Ok"),
])
def test_what_strangers_cost_is_counted(canister, method, args, answer):
    before, balance = counted()[0], cycles()
    assert answer in stranger(method, args).replace("_", "")
    if method in ("open_timer", "open_notify"):
        time.sleep(10)
    assert counted()[0] - before == pytest.approx(balance - cycles(), rel=0.1, abs=3 * STATUS)


def test_a_crash_is_charged_to_its_caller(canister):
    principal = icp("identity", "principal", "--identity", STRANGER).stdout.strip()
    call_canister(canister, "add_member", f'("{principal}")', example_dir=EXAMPLE_DIR)
    for method, by in [("open_crash", 0), ("member_crash", 3)]:
        before, balance = counted(), cycles()
        assert "crashed" in stranger(method, "(1_000_000 : nat64)")
        time.sleep(5)
        after = counted()
        assert after[2] == 0
        assert after[by] - before[by] == pytest.approx(balance - cycles(), rel=0.1)
        assert after[3 - by] == before[3 - by]


def test_strangers_wait_once_their_limit_is_used_up(canister):
    call_canister(canister, "set_amounts", '("0.1", "0.000001")', example_dir=EXAMPLE_DIR)
    before = cycles()
    assert "limit for new callers" in stranger("open_work", "(10 : nat64)")
    assert before - cycles() < STATUS
    assert "285" in call_canister(canister, "open_work", "(10 : nat64)", example_dir=EXAMPLE_DIR)
