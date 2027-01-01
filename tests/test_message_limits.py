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


MEMBERS = basilisk.update(allow=lambda: True, tc_per_caller_per_day=0.02)


def declare(name, decorator):
    limits._methods[name] = decorator(lambda: None)


def check(ic, method, args, size, subnet):
    needed = limits.read_arguments(method, size)
    if isinstance(needed, str):
        return needed
    return limits.admit(method, size, args[:needed], ic.balance, subnet, limits.HELD * subnet // NODES_13)


def inspect(ic, method, *args, who=ANN, size=100):
    ic.who, ic.instructions = who, 0
    kept, limits.meter = limits.meter, copy.deepcopy(limits.meter)
    answer = check(ic, method, args, size, NODES_13)
    limits.meter = kept
    return answer if isinstance(answer, str) else ""


def enter(ic, method, *args, who=ANN, size=100, subnet=NODES_13):
    ic.who, ic.instructions = who, 0
    ic.balance -= (limits._fees(size) - limits.RUN) * subnet // NODES_13
    answer = check(ic, method, args, size, subnet)
    ic.balance -= limits.RUN * subnet // NODES_13
    return answer


def run(ic, method, *args, cost=0, crash=False, subnet=NODES_13, **message):
    call = enter(ic, method, *args, subnet=subnet, **message)
    if isinstance(call, str):
        return call
    if call.saves:
        call.charge(0)
        refusal = call.start(args, b"DIDL", ic.balance)
        if refusal:
            call.end(False, ic.balance)
            return refusal
    if crash:
        call.end(True, ic.balance)
    ic.balance -= cost * subnet // NODES_13
    if not crash:
        ic.instructions = cost
        call.end(False, ic.balance)
    return call


def wait(ic, seconds):
    ic.now += seconds * 10**9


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


def test_only_the_arguments_that_allow_takes_are_read_early(ic):
    declare("join", basilisk.update(allow=lambda code, name: True))
    declare("post", basilisk.update(allow=lambda: True))
    declare("ask", basilisk.update(strangers=True))
    assert [limits.read_arguments(method, 9) for method in ("join", "post", "ask")] == [2, 0, 0]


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
    run(ic, "ask", crash=True, cost=10**9, subnet=NODES_13 * 34 // 13)
    assert "" == inspect(ic, "ask")


@pytest.mark.parametrize("strangers", [True, False])
def test_a_crash_is_charged_to_its_caller(ic, strangers):
    declare("crash", basilisk.update(strangers=True) if strangers else MEMBERS)
    for _ in range(2):
        assert not isinstance(run(ic, "crash", cost=10**10, crash=True), str)
    assert "limit" in inspect(ic, "crash")
    assert "limit" in run(ic, "crash")
    used = limits.meter.today if strangers else limits.meter.callers[ANN]
    assert used == 2 * (10**10 + limits._fees(100) + limits.LOOK)
    assert limits.meter.crashes == []


def test_crashes_of_several_callers_are_told_apart(ic):
    declare("crash", MEMBERS)
    calls = [enter(ic, "crash", who=who) for who in (ANN, BOB, ANN)]
    for call, cost in zip(calls, (10**9, 5 * 10**9, 2 * 10**9)):
        call.end(True, ic.balance)
        ic.balance -= cost
    limits.settle(ic.balance - limits.TIMER)
    assert limits.meter.callers == {ANN: 3 * 10**9 + 2 * limits.LOOK, BOB: 5 * 10**9 + limits.LOOK}


def test_what_others_cost_is_not_part_of_a_crash(ic):
    declare("crash", MEMBERS)
    declare("work", basilisk.update(allow=lambda: True))
    run(ic, "crash", crash=True)
    assert run(ic, "work", who=BOB, cost=3 * 10**10).saves
    assert not run(ic, "work", who=BOB).saves
    run(ic, "crash", crash=True)
    timer = limits.own_work(None, True)
    timer.begin(ic.balance)
    assert timer.saves
    assert limits.meter.callers == {ANN: 2 * (limits._fees(100) + limits.LOOK)}


@pytest.mark.parametrize("opened", [-3, 0, 1, 20])
def test_what_the_system_holds_for_open_calls_is_not_part_of_a_crash(ic, opened):
    declare("crash", MEMBERS)
    run(ic, "crash", cost=4 * 10**10, crash=True)
    limits.settle(ic.balance - opened * limits.HELD - limits.TIMER)
    assert limits.meter.callers[ANN] == 4 * 10**10 + limits._fees(100) + limits.LOOK


def test_a_balance_that_grew_after_a_crash_is_not_a_cost(ic):
    declare("crash", MEMBERS)
    run(ic, "crash", crash=True)
    limits.settle(ic.balance + 10**6 - limits.TIMER)
    assert limits.meter.callers[ANN] == limits._fees(100) + limits.LOOK


def test_a_crash_where_cycles_cost_nothing(ic):
    declare("crash", MEMBERS)
    ic.who = ANN
    limits.admit("crash", 100, (), ic.balance, 0, 0).end(True, ic.balance)
    assert not isinstance(limits.admit("crash", 100, (), ic.balance, 0, 0), str)
    assert (limits.meter.crashes, limits.meter.callers) == ([], {ANN: 0})


def test_a_loss_without_a_crash_is_nobodys(ic):
    declare("ask", basilisk.update(strangers=True))
    run(ic, "ask")
    ic.balance -= 10**12
    run(ic, "ask")
    assert limits.meter.today == 2 * limits._fees(100)


def test_others_may_use_up_the_limit_while_a_count_is_saved(ic):
    basilisk.limits(tc_strangers_per_day=1, tc_strangers_per_hour=0.01)
    declare("ask", basilisk.update(strangers=True))
    first, second = enter(ic, "ask"), enter(ic, "ask", who=BOB)
    assert first.start((), b"DIDL", ic.balance) == ""
    ic.instructions = 10**10
    first.end(False, ic.balance)
    assert "limit for new callers" in second.start((), b"DIDL", ic.balance)


def test_what_lets_in_once_is_asked_again(ic):
    codes = ["sesame"]
    declare("join", basilisk.update(allow=lambda code: code in codes, tc_per_caller_per_day=0.1))
    first, second = (enter(ic, "join", "sesame", who=who) for who in (ANN, BOB))
    assert first.start(("sesame",), b"DIDL", ic.balance) == ""
    assert first.arguments == b"DIDL"
    codes.remove("sesame")
    ic.who = BOB
    assert second.start(("sesame",), b"DIDL", ic.balance) == "You may not call join."


def test_who_has_no_limit_is_charged_to_nobody(ic):
    declare("work", basilisk.update(allow=lambda: True))
    assert run(ic, "work").who is None
    assert run(ic, "work", who=CONTROLLER).who is None


def test_calls_that_wait_reserve_what_they_may_cost(ic):
    basilisk.limits(tc_strangers_per_day=1, tc_strangers_per_hour=0.01)
    declare("ask", basilisk.update(strangers=True))
    waiting = []
    while not isinstance(call := enter(ic, "ask"), str):
        call.wait()
        call.wait()
        waiting.append(call)
    assert len(waiting) == 0.01 * limits.TC / limits.RESERVE
    wait(ic, 3600)
    assert inspect(ic, "ask") == ""
    for call, cost in zip(waiting, (3 * 10**9, 0, 0, 0, 0)):
        call.charge(cost)
        call.end(False, ic.balance)
    assert not any(limits.meter.waiting.values())
    call = enter(ic, "ask")
    call.wait()
    assert call.reserved == 3 * 10**9 + limits._fees(100)


def test_what_comes_back_is_not_counted(ic):
    declare("pay", basilisk.update(strangers=True))
    call = enter(ic, "pay")
    call.charge(10**9)
    call.charge(-(10**9))
    call.end(False, ic.balance)
    assert limits.meter.today == limits._fees(100)


def test_a_refused_canister_pays_for_the_refusal(ic):
    declare("closed", basilisk.update(allow=lambda: False))
    assert enter(ic, "closed", who=CANISTER) == "You may not call closed."
    limits.refused(100)
    assert ic.accepted == 2 * limits.RUN
    assert (limits.meter.paid, limits.meter.today) == (0, 0)


def test_a_timer_is_charged_to_who_set_it(ic):
    declare("later", basilisk.update(strangers=True))
    call = run(ic, "later")
    counted, ic.instructions = limits.meter.today, 0
    timer, cleared = limits.own_work(call, True), limits.own_work(call, True)
    timer.wait()
    timer.begin(ic.balance)
    timer.charge(7)
    assert not timer.end(False, ic.balance)
    assert limits.meter.today == counted + limits.TIMER + 7
    cleared.wait()
    assert not cleared.end(True, ic.balance)
    assert limits.meter.today == counted + limits.TIMER + 7
    assert not any(limits.meter.waiting.values()) and limits.meter.crashes == []


@pytest.mark.parametrize("timer, fee", [(True, limits.TIMER), (False, limits.RUN)])
def test_what_the_canister_does_by_itself_is_charged_to_nobody(ic, timer, fee):
    call = limits.own_work(None, timer)
    call.begin(ic.balance)
    call.wait()
    assert not call.end(False, ic.balance)
    assert limits.meter.paid == fee
    assert (limits.meter.today, limits.meter.callers, limits.meter.waiting) == (0, {}, {})
    assert not call.end(True, ic.balance)
