"""Who may call an update, how large it may be and what it may cost: basilisk/message_limits.py without a canister."""

import pytest

import basilisk
from basilisk import message_limits as limits

CONTROLLER, ANN, BOB = "controller", "ann" * 21, "bob" * 21
CANISTER = "rrkah-fqaaa-aaaaa-aaaaq-cai"


class FakeIC:
    def __init__(self):
        self.who, self.now, self.instructions, self.balance, self.stable, self.accepted = ANN, 10**18, 0, 10**14, 0, 0

    def caller(self):
        return self.who

    def is_controller(self, who):
        return who == CONTROLLER

    def time(self):
        return self.now

    def performance_counter(self, _):
        return self.instructions

    def stable64_size(self):
        return self.stable

    def msg_cycles_accept128(self, cycles):
        self.accepted += cycles


@pytest.fixture
def ic(monkeypatch):
    fake = FakeIC()
    monkeypatch.setattr(basilisk, "ic", fake)
    monkeypatch.setattr(limits, "meter", limits.Meter())
    monkeypatch.setattr(limits, "_rules", {})
    monkeypatch.setattr(limits, "_shared", {"day": 0.2, "hour": None})
    return fake


def inspect(ic, method, *args, who=ANN, size=100):
    """What inspect_message does: '' when the message is accepted."""
    ic.who = who
    needed = limits.read_arguments(method, size)
    answer = needed if isinstance(needed, str) else limits.admit(method, size, args if needed else ())
    return answer if isinstance(answer, str) else ""


def run(ic, method, *args, who=ANN, size=100, cost=0, crash=False):
    """The method's check of one message that costs `cost` instructions; a crash takes back what was counted."""
    ic.who, ic.instructions = who, 0
    before = {**vars(limits.meter), "callers": dict(limits.meter.callers)}
    refusal = limits.read_arguments(method, size)
    answer = refusal if isinstance(refusal, str) else limits.admit(method, size, args, ic.balance)
    if isinstance(answer, str):
        return answer
    ic.instructions = cost
    ic.balance -= cost + limits.RUN + limits.RECEIVE + limits.RECEIVE_BYTE * size
    if crash:
        vars(limits.meter).update(before)
    else:
        answer.charge(0)
    return answer


def wait(ic, seconds):
    ic.now += seconds * 10**9


def test_a_bare_update_is_for_controllers(ic):
    @basilisk.update
    def closed():
        pass

    assert inspect(ic, "closed", who=CONTROLLER) == ""
    assert inspect(ic, "closed") == "Only controllers may call closed."
    assert inspect(ic, "not_declared") == "Only controllers may call not_declared."


def test_allow_reads_the_caller_or_the_first_arguments(ic):
    basilisk.update(allow=lambda: ic.caller() == ANN)(lambda: None)
    assert inspect(ic, "<lambda>") == ""
    assert inspect(ic, "<lambda>", who=BOB) == "You may not call <lambda>."

    @basilisk.update(allow=lambda code: code == "sesame")
    def join(code, name):
        pass

    assert inspect(ic, "join", "sesame", "Ann") == ""
    assert inspect(ic, "join", "wrong", "Ann") == "You may not call join."


def test_an_error_in_allow_means_no(ic):
    @basilisk.update(allow=lambda: 1 / 0)
    def broken():
        pass

    assert inspect(ic, "broken") == "You may not call broken."


def test_size_is_checked_first(ic):
    @basilisk.update(strangers=True, max_bytes=50)
    def small():
        pass

    assert inspect(ic, "small", size=51) == "small takes at most 50 bytes."
    assert inspect(ic, "small", size=51, who=CONTROLLER) == ""


def test_a_query_is_open_only_to_whom_allow_lets_in(ic):
    @basilisk.query
    def read():
        pass

    @basilisk.query(allow=lambda: True)
    def certified():
        pass

    assert inspect(ic, "read") == "Only controllers may call read."
    assert inspect(ic, "certified") == ""
    with pytest.raises(TypeError):
        basilisk.query(strangers=True)


def test_strangers_share_a_limit_by_hour_and_day(ic):
    basilisk.limits(tc_strangers_per_day=0.02, tc_strangers_per_hour=lambda: 0.01)

    @basilisk.update(strangers=True)
    def open_to_all():
        pass

    for who in (ANN, BOB):
        assert not isinstance(run(ic, "open_to_all", who=who, cost=5 * 10**9), str)
    assert "limit for new callers" in inspect(ic, "open_to_all", who="carol")
    assert inspect(ic, "open_to_all", who=CONTROLLER) == ""
    wait(ic, 3600)
    assert inspect(ic, "open_to_all") == ""
    run(ic, "open_to_all", cost=10**10)
    wait(ic, 3600)
    assert "limit for new callers" in inspect(ic, "open_to_all")
    wait(ic, 86400)
    assert inspect(ic, "open_to_all") == ""


def test_an_hour_is_a_tenth_of_the_day(ic):
    basilisk.limits(tc_strangers_per_day=0.1)
    basilisk.update(strangers=True)(test_an_hour_is_a_tenth_of_the_day)
    run(ic, "test_an_hour_is_a_tenth_of_the_day", cost=10**10)
    assert "limit for new callers" in inspect(ic, "test_an_hour_is_a_tenth_of_the_day")


def test_a_known_caller_has_a_limit_of_their_own(ic):
    @basilisk.update(allow=lambda: True, tc_per_caller_per_day=0.01)
    def work():
        pass

    run(ic, "work", cost=10**10)
    assert inspect(ic, "work") == "You have used up today's limit. Try again tomorrow."
    assert inspect(ic, "work", who=BOB) == ""
    assert limits.meter.today == 0
    wait(ic, 86400)
    assert inspect(ic, "work") == ""


def test_an_amount_that_fails_lets_nobody_in(ic):
    @basilisk.update(allow=lambda: True, tc_per_caller_per_day=lambda: 1 / 0)
    def work():
        pass

    assert "today's limit" in inspect(ic, "work")


def test_a_crash_is_counted_from_the_balance(ic):
    @basilisk.update(strangers=True)
    def crash():
        pass

    run(ic, "crash")
    counted = limits.meter.today
    run(ic, "crash", cost=10**9, crash=True)
    assert limits.meter.today == counted
    wait(ic, 6)
    run(ic, "crash", cost=0)
    assert limits.meter.lost == 10**9 + limits.RUN + limits.RECEIVE + 100 * limits.RECEIVE_BYTE
    ic.balance += 10**13
    wait(ic, 6)
    run(ic, "crash")
    assert limits.meter.lost > 10**9  # a top-up takes nothing back


def test_cycles_that_come_back_are_not_lost(ic):
    @basilisk.update(strangers=True)
    def held():
        pass

    run(ic, "held")
    ic.balance -= 10**10
    wait(ic, 3)
    run(ic, "held")
    ic.balance += 10**10
    wait(ic, 3)
    run(ic, "held")
    assert limits.meter.lost == 0


def test_strangers_kept_out_by_a_loss_get_a_second_look(ic):
    @basilisk.update(strangers=True)
    def held():
        pass

    run(ic, "held")
    ic.balance -= 3 * 10**10
    wait(ic, 6)
    assert "limit for new callers" in run(ic, "held")
    assert "limit for new callers" in inspect(ic, "held")
    wait(ic, 60)
    assert inspect(ic, "held") == ""
    assert "limit for new callers" in run(ic, "held")  # still missing
    assert "limit for new callers" in inspect(ic, "held")
    ic.balance += 3 * 10**10
    wait(ic, 60)
    assert not isinstance(run(ic, "held"), str)
    assert limits.meter.lost == 0
    assert inspect(ic, "held") == ""


def test_storage_is_no_loss(ic):
    @basilisk.update(strangers=True)
    def small():
        pass

    run(ic, "small")
    ic.stable = 2**30 // 65536
    ic.balance -= 3600 * limits.STORE_GIB_SECOND
    wait(ic, 3600)
    run(ic, "small")
    assert limits.meter.lost == 0


def test_a_refused_canister_pays_for_the_refusal(ic):
    @basilisk.update(allow=lambda: False)
    def closed():
        pass

    assert run(ic, "closed", who=CANISTER) == "You may not call closed."
    assert ic.accepted == 2 * limits.RUN
    assert limits.meter.today == limits.RUN  # a canister pays for its own message


def test_a_timer_is_charged_to_who_set_it(ic):
    @basilisk.update(strangers=True)
    def later():
        pass

    call = run(ic, "later")
    counted, ic.instructions = limits.meter.today, 0
    limits.timer(call).charge(7)
    assert limits.meter.today == counted + limits.TIMER + 7
    limits.timer(None).charge(7)
    assert limits.meter.today == counted + limits.TIMER + 7
