from basilisk import Async, blob, ic, limits, match, nat64, Principal, query, text, update
from basilisk.message_limits import meter

members = []
amounts = {"caller": 0.1, "day": 0.2}

limits(tc_strangers_per_day=lambda: amounts["day"], tc_strangers_per_hour=lambda: amounts["day"])


def is_member():
    return str(ic.caller()) in members


def knows_code(code):
    return code == "open sesame"


def work(rounds):
    return sum(i * i for i in range(rounds))


@update
def add_member(principal: text) -> nat64:
    members.append(principal)
    return len(members)


@update
def set_amounts(caller_tc: text, day_tc: text) -> text:
    amounts.update(caller=float(caller_tc), day=float(day_tc))
    return "ok"


@update(allow=is_member, tc_per_caller_per_day=lambda: amounts["caller"])
def member_work(rounds: nat64) -> nat64:
    return work(rounds)


@update(allow=is_member, tc_per_caller_per_day=lambda: amounts["caller"])
def member_crash(rounds: nat64) -> nat64:
    work(rounds)
    raise ValueError("crashed")


@update(allow=knows_code, max_bytes=100)
def join(code: text, name: text) -> text:
    return f"welcome {name}"


@update(strangers=True)
def open_work(rounds: nat64) -> nat64:
    return work(rounds)


@update(strangers=True)
def open_crash(rounds: nat64) -> nat64:
    work(rounds)
    raise ValueError("crashed")


@update(strangers=True)
def open_call(target: Principal, method: text, payment: nat64) -> Async[text]:
    result = yield ic.call_raw(target, method, ic.candid_encode("()"), payment)
    return match(result, {"Ok": lambda _: "answered", "Err": lambda error: str(error)})


@update(strangers=True)
def open_call_then_crash(target: Principal, method: text, payment: nat64) -> Async[text]:
    yield ic.call_raw(target, method, ic.candid_encode("()"), payment)
    raise ValueError("crashed")


@update(strangers=True)
def open_timer(rounds: nat64) -> text:
    ic.set_timer(0, lambda: work(rounds))
    return "set"


@update(strangers=True)
def open_notify(target: Principal, method: text, payment: nat64) -> text:
    return str(ic.notify_raw(target, method, ic.candid_encode("()"), payment))


@query
def read() -> text:
    return "read"


@query(allow=is_member)
def member_read() -> text:
    return "read"


@query
def counted() -> text:
    members_used = sum(meter.callers.values())
    reserved = sum(call.reserved for calls in meter.waiting.values() for call in calls)
    return f"{meter.today} {meter.this_hour} {len(meter.crashes)} {members_used} {reserved} {meter.paid}"
