"""Who may call an update, how large it may be and what it may cost: basilisk/message_limits.py without a canister."""

import copy
import functools

import pytest

import basilisk
from basilisk import message_limits as limits

CONTROLLER, ANN, BOB = "controller", "ann" * 21, "bob" * 21
CANISTER = "rrkah-fqaaa-aaaaa-aaaaq-cai"


NODES_13 = 500 * 10**9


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
        return cycles


@pytest.fixture
def ic(monkeypatch):
    fake = FakeIC()
    monkeypatch.setattr(basilisk, "ic", fake)
    monkeypatch.setattr(limits, "meter", limits.Meter())
    monkeypatch.setattr(limits, "_methods", {})
    monkeypatch.setattr(limits, "_shared", {"day": 0.2, "hour": None})
    return fake


def declare(name, decorator):
    """What a canister's main.py does with `@decorator def name(): ...`."""
    limits._methods[name] = decorator(lambda: None)


def inspect(ic, method, *args, who=ANN, size=100):
    """What inspect_message does: '' when the message is accepted."""
    ic.who, ic.instructions = who, 0
    needed = limits.read_arguments(method, size, True)
    answer = needed if isinstance(needed, str) else limits.admit(method, size, args if needed else ())
    return answer if isinstance(answer, str) else ""


def enter(ic, method, *args, who=ANN, size=100, subnet=NODES_13):
    """The method's check of one message, paid by the canister whatever the answer."""
    ic.who, ic.instructions = who, 0
    refusal = limits.read_arguments(method, size, False)
    answer = refusal if isinstance(refusal, str) else limits.admit(method, size, args, ic.balance, subnet)
    ic.balance -= limits._fees(size) * subnet // NODES_13
    return answer


def run(ic, method, *args, cost=0, crash=False, subnet=NODES_13, **message):
    """One message whose work takes `cost` instructions. A crash before the first wait takes back what was counted."""
    before = copy.deepcopy(limits.meter)
    call = enter(ic, method, *args, subnet=subnet, **message)
    if isinstance(call, str):
        return call
    if call.careful:
        call.wait()
    elif crash:
        limits.meter = before
    ic.instructions, ic.balance = cost, ic.balance - cost * subnet // NODES_13
    if call.careful or not crash:
        call.end(crash)
    return call


def wait(ic, seconds):
    ic.now += seconds * 10**9


def lose(ic, cycles):
    """Cycles leave the balance and no call is to blame."""
    declare("nothing", basilisk.update)
    run(ic, "nothing", who=CONTROLLER)
    ic.balance -= cycles
    run(ic, "nothing", who=CONTROLLER)


def test_a_bare_update_is_for_controllers(ic):
    declare("closed", basilisk.update)
    assert inspect(ic, "closed", who=CONTROLLER) == ""
    assert inspect(ic, "closed") == "Only controllers may call closed."
    assert inspect(ic, "not_declared") == "Only controllers may call not_declared."


def test_allow_reads_the_caller_or_the_first_arguments(ic):
    declare("post", basilisk.update(allow=lambda: ic.caller() == ANN))
    assert inspect(ic, "post") == ""
    assert inspect(ic, "post", who=BOB) == "You may not call post."
    declare("join", basilisk.update(allow=lambda code: code == "sesame"))
    assert inspect(ic, "join", "sesame", "Ann") == ""
    assert inspect(ic, "join", "wrong", "Ann") == "You may not call join."


@pytest.mark.parametrize("allow", [lambda: 1 / 0, lambda: {"Err": "no"}, lambda: 1, lambda: None])
def test_only_true_lets_in(ic, allow):
    declare("closed", basilisk.update(allow=allow))
    assert inspect(ic, "closed") == "You may not call closed."


def test_allow_is_a_plain_function(ic):
    def waits():
        yield

    async def later():
        pass

    for allow in (waits, later, ic.caller, functools.partial(waits), True):
        with pytest.raises(TypeError, match="allow takes a function"):
            basilisk.update(allow=allow)


def test_size_is_checked_first(ic):
    declare("small", basilisk.update(strangers=True, max_bytes=50))
    assert inspect(ic, "small", size=51) == "small takes at most 50 bytes."
    assert inspect(ic, "small", size=51, who=CONTROLLER) == ""


def test_arguments_are_read_early_only_when_needed(ic):
    declare("join", basilisk.update(allow=lambda code: True))
    declare("post", basilisk.update(allow=lambda: True))
    declare("ask", basilisk.update(strangers=True))
    assert [limits.read_arguments(m, 9, True) for m in ("join", "post", "ask")] == [True, False, False]
    assert [limits.read_arguments(m, 9, False) for m in ("join", "post", "ask")] == [True, False, True]


def test_who_may_send_a_query_as_an_update(ic):
    declare("read", basilisk.query)
    declare("certified", basilisk.query(allow=lambda: ic.caller() == ANN))
    assert inspect(ic, "read") == "Only controllers may call read."
    assert inspect(ic, "read", who=CANISTER) == ""
    assert inspect(ic, "certified") == ""
    assert inspect(ic, "certified", who=CANISTER) == "You may not call certified."
    with pytest.raises(TypeError):
        basilisk.query(strangers=True)


def test_strangers_share_a_limit_by_hour_and_day(ic):
    basilisk.limits(tc_strangers_per_day=0.02, tc_strangers_per_hour=lambda: 0.01)
    declare("ask", basilisk.update(strangers=True))
    for who in (ANN, BOB):
        assert not isinstance(run(ic, "ask", who=who, cost=5 * 10**9), str)
    assert "limit for new callers" in inspect(ic, "ask", who="carol")
    assert inspect(ic, "ask", who=CONTROLLER) == ""
    wait(ic, 3600)
    assert inspect(ic, "ask") == ""
    run(ic, "ask", cost=10**10)
    wait(ic, 3600)
    assert "limit for new callers" in inspect(ic, "ask")
    wait(ic, 86400)
    assert inspect(ic, "ask") == ""


def test_an_hour_is_a_tenth_of_the_day(ic):
    basilisk.limits(tc_strangers_per_day=0.1)
    declare("ask", basilisk.update(strangers=True))
    run(ic, "ask", cost=10**10)
    assert "limit for new callers" in inspect(ic, "ask")


def test_a_known_caller_has_a_limit_of_their_own(ic):
    declare("work", basilisk.update(allow=lambda: True, tc_per_caller_per_day=0.01))
    run(ic, "work", cost=10**10)
    assert inspect(ic, "work") == "You have used up today's limit. Try again tomorrow."
    assert inspect(ic, "work", who=BOB) == ""
    assert limits.meter.today == 0
    wait(ic, 86400)
    assert inspect(ic, "work") == ""


@pytest.mark.parametrize("amount", [lambda: 1 / 0, float("nan"), 0])
def test_an_amount_that_fails_lets_nobody_in(ic, amount):
    declare("work", basilisk.update(allow=lambda: True, tc_per_caller_per_day=amount))
    assert "today's limit" in inspect(ic, "work")


def test_a_larger_subnet_costs_more(ic):
    declare("ask", basilisk.update(strangers=True))
    run(ic, "ask", cost=10**9, subnet=NODES_13 * 34 // 13)
    assert limits.meter.today == pytest.approx((10**9 + limits._fees(100)) * 34 / 13, abs=10)
    run(ic, "ask", subnet=NODES_13 * 34 // 13)
    assert abs(limits.meter.missing) < 10


def test_a_first_crash_is_missing_from_the_balance(ic):
    declare("crash", basilisk.update(strangers=True))
    run(ic, "crash")
    counted = limits.meter.today
    run(ic, "crash", cost=10**9, crash=True)
    assert limits.meter.today == counted
    run(ic, "crash")
    assert limits.meter.missing == 10**9 + limits._fees(100)
    ic.balance += 10**13
    run(ic, "crash")
    assert limits.meter.missing == 0


@pytest.mark.parametrize("strangers", [True, False])
def test_once_much_is_missing_a_crash_is_charged_to_its_caller(ic, strangers):
    rule = {"strangers": True} if strangers else {"allow": lambda: True, "tc_per_caller_per_day": 0.02}
    declare("crash", basilisk.update(**rule))
    lose(ic, limits.CRASHES)
    for _ in range(2):
        assert run(ic, "crash", cost=10**10, crash=True).careful
    assert "limit" in run(ic, "crash")
    used = limits.meter.today if strangers else limits.meter.callers[ANN]
    assert used == 2 * (10**10 + limits._fees(100))
    assert limits.meter.missing == limits.CRASHES
    assert limits.meter.reserved == {}


def test_a_loss_nobody_caused_keeps_nobody_out(ic):
    declare("ask", basilisk.update(strangers=True))
    lose(ic, 50 * limits.CRASHES)
    assert run(ic, "ask").careful
    assert limits.meter.today == limits._fees(100)
    ic.balance += 50 * limits.CRASHES  # the system had only held it back
    run(ic, "ask")
    assert not run(ic, "ask").careful


def test_what_lets_in_once_is_asked_again_after_the_wait(ic):
    codes = ["sesame"]
    declare("join", basilisk.update(allow=lambda code: code in codes, tc_per_caller_per_day=0.1))
    declare("ask", basilisk.update(strangers=True))
    lose(ic, limits.CRASHES)
    first, second = (enter(ic, "join", "sesame", who=who) for who in (ANN, BOB))
    assert first.start(("sesame",), b"DIDL")
    assert first.arguments == b"DIDL"
    codes.remove("sesame")
    assert not second.start(("sesame",), b"DIDL")
    assert enter(ic, "ask").start((), b"DIDL")


def test_who_has_no_limit_never_waits(ic):
    declare("work", basilisk.update(allow=lambda: True))
    lose(ic, 2 * limits.CRASHES)
    assert not run(ic, "work").careful


def test_a_new_day_forgets_what_is_missing(ic):
    lose(ic, 2 * limits.CRASHES)
    wait(ic, 86400)
    run(ic, "nothing", who=CONTROLLER)
    assert limits.meter.missing == 0


def test_storage_is_not_missing(ic):
    declare("ask", basilisk.update(strangers=True))
    run(ic, "ask")
    ic.stable = 2**30 // 65536
    ic.balance -= 3600 * limits.STORE_GIB_SECOND
    wait(ic, 3600)
    run(ic, "ask")
    assert limits.meter.missing == 0


def test_messages_sent_together_reserve_what_they_may_cost(ic):
    basilisk.limits(tc_strangers_per_day=1, tc_strangers_per_hour=0.01)
    declare("ask", basilisk.update(strangers=True))
    waiting = []
    while not isinstance(call := enter(ic, "ask"), str):
        call.wait()
        waiting.append(call)
    assert len(waiting) == 0.01 * limits.TC / limits.RESERVE
    for call in waiting:
        call.charge(10**9)
        call.end(False)
    assert limits.meter.reserved == {}
    enter(ic, "ask").wait()
    assert limits.meter.reserved == {limits.STRANGERS: 10**9 + limits._fees(100)}


def test_what_comes_back_is_not_counted(ic):
    declare("pay", basilisk.update(strangers=True))
    call = enter(ic, "pay")
    call.charge(10**9)
    call.charge(-(10**9))
    call.end(False)
    assert limits.meter.today == limits._fees(100)


def test_a_refused_canister_pays_for_the_refusal(ic):
    declare("closed", basilisk.update(allow=lambda: False))
    declare("nothing", basilisk.update)
    run(ic, "nothing", who=CONTROLLER)
    expected = limits.meter.expected
    assert enter(ic, "closed", who=CANISTER) == "You may not call closed."
    limits.refused(100)
    assert ic.accepted == 2 * limits.RUN  # a canister pays for sending its message
    assert limits.meter.expected == expected
    assert limits.meter.today == 0


def test_a_timer_is_charged_to_who_set_it(ic):
    declare("later", basilisk.update(strangers=True))
    call = run(ic, "later")
    counted, ic.instructions = limits.meter.today, 0
    timer = limits.own_work(call, True)
    timer.charge(7)
    assert limits.meter.today == counted + limits.TIMER + 7


@pytest.mark.parametrize("timer, fee", [(True, limits.TIMER), (False, limits.RUN)])
def test_what_the_canister_does_by_itself_is_charged_to_nobody(ic, timer, fee):
    declare("nothing", basilisk.update)
    run(ic, "nothing", who=CONTROLLER)
    expected, ic.instructions = limits.meter.expected, 0
    call = limits.own_work(None, timer)
    call.wait()
    call.end(False)
    assert limits.meter.expected == expected - fee
    assert (limits.meter.today, limits.meter.callers, limits.meter.reserved) == (0, {}, {})
