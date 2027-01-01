"""Who may call an update, how large the message may be and what it may cost. See the README."""


import sys
from typing import Any, Callable, Optional, Union

import basilisk

Amount = Union[int, float, Callable[[], float]]

HOUR = 3600 * 10**9
DAY = 24 * HOUR
TC = 10**12
STRANGERS = "strangers"

# What a subnet of 13 nodes charges; Meter.scale makes it fit a larger one.
RUN = 5_400_000
RECEIVE, RECEIVE_BYTE = 1_200_000, 2_000
CALL = 260_000
TIMER = 3 * RUN + CALL
NEW_CANISTER = 500 * 10**9
MOST = 41 * 10**9
RESERVE = 2 * 10**9
MINUTE = 60 * 10**9

GENERATOR_OR_COROUTINE = 0x2A0


class Rule:
    def __init__(
        self,
        max_bytes: int = 0,
        allow: Any = None,
        strangers: bool = False,
        tc_per_caller_per_day: Optional[Amount] = None,
        query: bool = False,
    ) -> None:
        if allow and (type(allow) is not type(_cycles) or allow.__code__.co_flags & GENERATOR_OR_COROUTINE):
            raise TypeError("allow takes a function that returns True or False")
        self.max_bytes, self.allow, self.strangers, self.query = max_bytes, allow, strangers, query
        self.tc_per_caller_per_day = tc_per_caller_per_day
        self.arguments = allow.__code__.co_argcount if allow else 0
        self.largest = 0


_methods: dict = vars(sys.modules["__main__"])
_shared: dict = {"day": 0.2, "hour": None}


def update(
    _func: Optional[Callable[..., Any]] = None,
    *,
    guard: Optional[Callable[..., Any]] = None,
    max_bytes: int = 4_000,
    allow: Optional[Callable[..., Any]] = None,
    strangers: bool = False,
    tc_per_caller_per_day: Optional[Amount] = None,
) -> Callable[..., Any]:
    """Controllers may always call. `allow` lets in whom it returns True for: it reads the caller, or the method's
    first arguments when it takes any. `strangers` lets in everybody else, under the limit they share."""
    return _ruled(_func, Rule(max_bytes, allow, strangers, tc_per_caller_per_day))


def query(
    _func: Optional[Callable[..., Any]] = None,
    *,
    guard: Optional[Callable[..., Any]] = None,
    max_bytes: int = 4_000,
    allow: Optional[Callable[..., Any]] = None,
) -> Callable[..., Any]:
    """Everybody may query for free. Sent as an update, or by another canister, a query costs the canister and cannot
    be counted, because what it writes is thrown away: `allow` says who may do that. Without it, controllers may send
    it as an update, and every canister may query."""
    return _ruled(_func, Rule(max_bytes, allow, query=True))


composite_query = query


def _ruled(func: Optional[Callable[..., Any]], rule: Rule) -> Callable[..., Any]:
    def decorator(func: Callable[..., Any]) -> Callable[..., Any]:
        func._limits = rule  # type: ignore[attr-defined]
        return func

    return decorator if func is None else decorator(func)


def limits(*, tc_strangers_per_day: Amount = 0.2, tc_strangers_per_hour: Optional[Amount] = None) -> None:
    """What all strangers together may spend, in trillions of cycles. An hour's share is a tenth of the day's."""
    _shared.update(day=tc_strangers_per_day, hour=tc_strangers_per_hour)


def _cycles(amount: Amount) -> float:
    try:
        return (amount() if callable(amount) else amount) * TC
    except Exception:
        return 0


class Meter:
    def __init__(self) -> None:
        self.day = self.hour = self.today = self.this_hour = 0
        self.callers: dict = {}
        self.waiting: dict = {}
        self.crashes: list = []
        self.paid = 0
        self.scale = 1.0

    def turn(self, now: int) -> None:
        if now // HOUR != self.hour:
            self.hour, self.this_hour = now // HOUR, 0
        if now // DAY != self.day:
            self.day, self.today, self.callers, self.waiting = now // DAY, 0, {}, {}

    def count(self, who: Optional[str], cycles: int) -> None:
        if who == STRANGERS:
            self.today = max(0, self.today + cycles)
            self.this_hour = max(0, self.this_hour + cycles)
        elif who:
            self.callers[who] = max(0, self.callers.get(who, 0) + cycles)

    def settle(self, balance: int, now: int) -> bool:
        """The last crash waits while more is gone than it can cost: the system holds cycles back for open calls."""
        most = int(MOST * self.scale)
        while self.crashes:
            who, before, when = self.crashes[0]
            after = self.crashes[1][1] if self.crashes[1:] else balance + self.paid
            if before - after > most and not self.crashes[1:] and now - when < MINUTE:
                return False
            self.count(who, min(max(0, before - after), most) + int(TIMER * self.scale))
            del self.crashes[0]
        return True

    def used_up(self, who: str, used: int, amount: float, since: int = 0) -> bool:
        waiting = self.waiting.get(who, {}).items()
        return not used + sum(call.reserved for call, hour in waiting if hour >= since) < amount

    def refusal(self, who: str, rule: "Rule") -> str:
        if any(crashed == who for crashed, _, _ in self.crashes):
            return "The last call failed. Try again in a moment."
        if who != STRANGERS:
            full = self.used_up(who, self.callers.get(who, 0), _cycles(rule.tc_per_caller_per_day or 0))
            return "You have used up today's limit. Try again tomorrow." if full else ""
        day = _cycles(_shared["day"])
        hour = day / 10 if _shared["hour"] is None else _cycles(_shared["hour"])
        full = self.used_up(who, self.today, day) or self.used_up(who, self.this_hour, hour, self.hour)
        return "The limit for new callers is used up. Try again later." if full else ""


meter = Meter()


class Call:

    def __init__(self, method: str, who: Optional[str], rule: Rule, fees: int) -> None:
        self.method, self.who, self.rule, self.fees = method, who, rule, fees
        self.counted: Optional[int] = None
        self.spent = self.reserved = 0
        self.arguments: Optional[bytes] = None

    def begin(self) -> None:
        self.counted = -self.fees

    def charge(self, cycles: int) -> None:
        now = basilisk.ic.performance_counter(1)
        spent = int((now - self.counted) * meter.scale) + cycles
        self.counted = now
        self.spent += spent
        meter.paid += spent
        meter.count(self.who, spent)

    def wait(self) -> None:
        if self.who and not self.reserved:
            self.reserved = max(self.rule.largest, RESERVE)
            meter.waiting.setdefault(self.who, {})[self] = meter.hour

    def start(self, args: tuple, encoded: bytes, balance: int) -> str:
        self.arguments = encoded
        meter.turn(basilisk.ic.time())
        meter.settle(balance, basilisk.ic.time())
        return _judge(self.method, self.rule, args)[1]

    def end(self, crashed: bool, balance: int) -> bool:
        if crashed and self.counted is not None:
            meter.crashes.append((self.who, balance + meter.paid, basilisk.ic.time()))
        elif self.counted is not None:
            self.charge(0)
            if self.reserved:
                self.rule.largest = max(self.rule.largest, self.spent)
        if self.reserved:
            meter.waiting.get(self.who, {}).pop(self, None)
        return crashed and self.counted is not None and self.who is not None


def own_work(parent: Optional[Call], timer: bool) -> Call:
    if timer:
        return Call(parent.method, parent.who, parent.rule, TIMER) if parent else Call("", None, Rule(), TIMER)
    call = Call("", None, Rule(), RUN)
    call.begin()
    return call


def settle(balance: int, now: int) -> bool:
    meter.paid += int(TIMER * meter.scale)
    return meter.settle(balance, now)


def _from_canister() -> bool:
    return len(str(basilisk.ic.caller())) == 27


def _rule(method: str) -> Rule:
    return getattr(_methods.get(method), "_limits", None) or Rule()


def _fees(size: int) -> int:
    return RUN + (0 if _from_canister() else RECEIVE + RECEIVE_BYTE * size)


def _open(rule: Rule) -> bool:
    return basilisk.ic.is_controller(basilisk.ic.caller()) or (rule.query and not rule.allow and _from_canister())


def read_arguments(method: str, size: int) -> Union[int, str]:
    rule = _rule(method)
    if _open(rule):
        return 0
    if not (rule.allow or rule.strangers):
        return f"Only controllers may call {method}."
    if size > rule.max_bytes:
        return f"{method} takes at most {rule.max_bytes} bytes."
    return rule.arguments


def _judge(method: str, rule: Rule, args: tuple) -> tuple:
    if _open(rule):
        return None, ""
    try:
        known = rule.allow is not None and rule.allow(*args[: rule.arguments]) is True
    except Exception:
        known = False
    if known and rule.tc_per_caller_per_day is None:
        return None, ""
    if not (known or rule.strangers):
        return None, f"You may not call {method}."
    who = str(basilisk.ic.caller()) if known else STRANGERS
    return who, meter.refusal(who, rule)


def admit(method: str, size: int, args: tuple, balance: int, new_canister: int) -> Union[Call, str]:
    now = basilisk.ic.time()
    meter.turn(now)
    meter.scale = new_canister / NEW_CANISTER
    fees = _fees(size)
    meter.settle(balance + int((fees - RUN) * meter.scale), now)
    rule = _rule(method)
    who, refusal = _judge(method, rule, args)
    if refusal:
        return refusal
    call = Call(method, who, rule, fees)
    call.begin()
    return call


def refused(size: int) -> None:
    cost = int((_fees(size) + RUN + basilisk.ic.performance_counter(1)) * meter.scale)
    meter.paid += cost - basilisk.ic.msg_cycles_accept128(cost)
