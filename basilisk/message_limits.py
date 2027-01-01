"""Who may call an update, how large the message may be and what it may cost.

A message from outside is checked twice: before it is accepted, when refusing it is free, and in the method. A call
from another canister is checked in the method only. Counts are kept in memory, so an upgrade starts them again.
"""

from typing import Any, Callable, Optional, Union

import basilisk

Amount = Union[int, float, Callable[[], float]]

HOUR = 3600 * 10**9
DAY = 24 * HOUR
TC = 10**12
STRANGERS = "strangers"

# What a subnet of 13 nodes charges, in cycles. On a larger one the difference counts as a loss.
RUN = 5_400_000
RECEIVE, RECEIVE_BYTE = 1_200_000, 2_000
CALL, CALL_BYTE = 260_000, 1_000
STORE_GIB_SECOND = 127_000
TIMER = 3 * RUN + CALL

# The system holds cycles back while a timer starts, so a loss counts once it has lasted for SETTLE. When only a loss
# keeps strangers out, one message in LOOK_AGAIN gets to the method, which reads the balance again.
SETTLE = 5 * 10**9
LOOK_AGAIN = 60 * 10**9


class Rule:
    def __init__(self, max_bytes: int, allow: Any, strangers: bool, tc_per_caller_per_day: Optional[Amount]) -> None:
        self.max_bytes, self.allow, self.strangers = max_bytes, allow, strangers
        self.tc_per_caller_per_day = tc_per_caller_per_day


CLOSED = Rule(0, None, False, None)
_rules: dict = {}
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
    """Controllers may always call. `allow` lets in whom it answers yes for: it reads the caller, or the method's first
    arguments when it takes any. `strangers` lets in everybody else, under the limit they share."""

    def decorator(func: Callable[..., Any]) -> Callable[..., Any]:
        _rules[func.__name__] = Rule(max_bytes, allow, strangers, tc_per_caller_per_day)
        return func

    return decorator if _func is None else decorator(_func)


def query(
    _func: Optional[Callable[..., Any]] = None,
    *,
    guard: Optional[Callable[..., Any]] = None,
    max_bytes: int = 4_000,
    allow: Optional[Callable[..., Any]] = None,
) -> Callable[..., Any]:
    """Everybody may query for free. `allow` says who may send the query as an update, which the canister pays for and
    cannot count: what a query writes is thrown away."""
    return update(_func, max_bytes=max_bytes, allow=allow)


composite_query = query


def limits(*, tc_strangers_per_day: Amount = 0.2, tc_strangers_per_hour: Optional[Amount] = None) -> None:
    """What all strangers together may spend, in trillions of cycles. An hour's share is a tenth of the day's."""
    _shared.update(day=tc_strangers_per_day, hour=tc_strangers_per_hour)


def _cycles(amount: Amount) -> float:
    try:
        return (amount() if callable(amount) else amount) * TC
    except Exception:
        return 0


def _wanted(allow: Optional[Callable[..., Any]]) -> int:
    return allow.__code__.co_argcount if allow else 0


class Meter:
    def __init__(self) -> None:
        self.day = self.hour = 0
        self.today = self.this_hour = self.lost = 0
        self.callers: dict = {}
        self.expected: Optional[int] = None
        self.missing: Optional[int] = None
        self.looked = 0

    def turn(self, now: int) -> None:
        if now // HOUR != self.hour:
            self.hour, self.this_hour = now // HOUR, 0
        if now // DAY != self.day:
            self.day, self.today, self.lost, self.callers = now // DAY, 0, 0, {}

    def count(self, who: Optional[str], cycles: int) -> None:
        if self.expected is not None:
            self.expected -= cycles
        if who == STRANGERS:
            self.today += cycles
            self.this_hour += cycles
        elif who:
            self.callers[who] = self.callers.get(who, 0) + cycles

    def settle(self, balance: int, now: int) -> None:
        """Count what left the balance and no call explains: a call that crashed takes its own count back."""
        if self.expected is None:
            self.expected, self.looked = balance, now
            return
        missing = self.expected - balance
        self.missing = missing if self.missing is None else min(self.missing, missing)
        if now - self.looked < SETTLE:
            return
        stored = basilisk.ic.stable64_size() * 65536 * (now - self.looked) * STORE_GIB_SECOND // (2**30 * 10**9)
        lost = self.missing - stored
        # Cycles that came back undo their loss; a top-up is larger and undoes nothing.
        lost = 0 if lost < -self.lost - 20 * RUN else max(lost, -self.lost)
        self.lost += lost
        self.today += lost
        self.this_hour = max(0, self.this_hour + lost)
        self.expected -= self.missing
        self.missing, self.looked = None, now

    def strangers_wait(self, now: int) -> bool:
        day = _cycles(_shared["day"])
        hour = day / 10 if _shared["hour"] is None else _cycles(_shared["hour"])
        lost = self.lost if now - self.looked >= LOOK_AGAIN else 0
        return self.today - lost >= day or self.this_hour - lost >= hour


meter = Meter()


class Call:
    """Who pays for a call, and how much of it is counted so far."""

    def __init__(self, who: Optional[str], fees: int) -> None:
        self.who, self.counted = who, -fees

    def charge(self, cycles: int) -> None:
        now = basilisk.ic.performance_counter(1)
        meter.count(self.who, now - self.counted + cycles)
        self.counted = now


def timer(parent: Optional[Call]) -> Call:
    """A timer's work is charged to whoever's call set it."""
    return Call(parent.who if parent else None, TIMER)


def read_arguments(method: str, size: int) -> Union[bool, str]:
    """Whether `admit` needs the arguments, or why the message is refused without reading them."""
    if basilisk.ic.is_controller(basilisk.ic.caller()):
        return False
    rule = _rules.get(method, CLOSED)
    if not (rule.allow or rule.strangers):
        return f"Only controllers may call {method}."
    if size > rule.max_bytes:
        return f"{method} takes at most {rule.max_bytes} bytes."
    return rule.strangers or _wanted(rule.allow) > 0


def _judge(method: str, args: tuple, now: int) -> tuple:
    """Who pays for the call, and why it is refused ('' when it is not)."""
    caller = basilisk.ic.caller()
    if basilisk.ic.is_controller(caller):
        return None, ""
    rule = _rules[method]
    try:
        known = rule.allow and rule.allow(*args[: _wanted(rule.allow)])
    except Exception:
        known = False
    if known:
        if rule.tc_per_caller_per_day is None:
            return None, ""
        who = str(caller)
        full = meter.callers.get(who, 0) >= _cycles(rule.tc_per_caller_per_day)
        return who, "You have used up today's limit. Try again tomorrow." if full else ""
    if not rule.strangers:
        return STRANGERS, f"You may not call {method}."
    return STRANGERS, "The limit for new callers is used up. Try again later." if meter.strangers_wait(now) else ""


def admit(method: str, size: int, args: tuple, balance: Optional[int] = None) -> Union[Call, str]:
    """The call to count on, or why it is refused. Only the method gives the balance, and only there counts are kept."""
    now = basilisk.ic.time()
    meter.turn(now)
    if balance is not None:
        meter.settle(balance, now)
    who, refusal = _judge(method, args, now)
    from_canister = len(str(basilisk.ic.caller())) == 27
    call = Call(who, RUN + (0 if from_canister else RECEIVE + RECEIVE_BYTE * size))
    if refusal and balance is not None:
        basilisk.ic.msg_cycles_accept128(2 * RUN)
        call.charge(0)
    return refusal or call
