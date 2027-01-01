"""Who may call an update, how large the message may be and what it may cost.

A message from outside is checked twice: before it is accepted, when refusing it is free, and in the method. A call
from another canister is checked in the method only. Counts are kept in memory, so an upgrade starts them again.
"""

import sys
from typing import Any, Callable, Optional, Union

import basilisk

Amount = Union[int, float, Callable[[], float]]

HOUR = 3600 * 10**9
DAY = 24 * HOUR
TC = 10**12
STRANGERS = "strangers"

# What a subnet of 13 nodes charges, in cycles. Meter.scale makes it fit a larger one, by the price of a new canister.
RUN = 5_400_000
RECEIVE, RECEIVE_BYTE = 1_200_000, 2_000
CALL = 260_000
STORE_GIB_SECOND = 127_000
TIMER = 3 * RUN + CALL
NEW_CANISTER = 500 * 10**9

# A call that crashes before it first waits takes its own count back. Once CRASHES have left the balance without a
# count, the calls of everybody with a limit begin with a wait, so that the next crash is charged to who caused it.
CRASHES = 10 * 10**9
# What is reserved for a call that waits, or for a timer, until one of its method has ended.
RESERVE = 2 * 10**9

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
        self.reserved: dict = {}
        self.scale = 1.0
        # The balance if every count is right, and how much less it was at the last look.
        self.expected: Optional[int] = None
        self.missing = self.looked = 0
        self.crashed: list = []

    def turn(self, now: int) -> None:
        if now // HOUR != self.hour:
            self.hour, self.this_hour = now // HOUR, 0
        if now // DAY != self.day:
            self.day, self.today, self.callers, self.expected = now // DAY, 0, {}, None

    def count(self, who: Optional[str], cycles: int) -> None:
        if who == STRANGERS:
            self.today = max(0, self.today + cycles)
            self.this_hour = max(0, self.this_hour + cycles)
        elif who:
            self.callers[who] = max(0, self.callers.get(who, 0) + cycles)

    def pay(self, cycles: int) -> None:
        if self.expected is not None:
            self.expected -= cycles

    def look(self, balance: int, now: int) -> None:
        """Charge what left the balance without a count to the calls that crashed since the last look."""
        if self.expected is None:
            self.expected, self.missing, self.looked = balance, 0, now
        stored = basilisk.ic.stable64_size() * 65536 * (now - self.looked) * STORE_GIB_SECOND // (2**30 * 10**9)
        self.expected = max(self.expected - int(stored * self.scale), balance)
        missing = self.expected - balance
        if self.crashed:
            lost = max(0, missing - self.missing)
            for who in self.crashed:
                self.count(who, lost // len(self.crashed))
            self.pay(lost)
            missing, self.crashed = missing - lost, []
        self.missing, self.looked = missing, now

    def used_up(self, who: str, used: int, amount: float) -> bool:
        return not used + self.reserved.get(who, 0) < amount

    def strangers_wait(self) -> bool:
        day = _cycles(_shared["day"])
        hour = day / 10 if _shared["hour"] is None else _cycles(_shared["hour"])
        return self.used_up(STRANGERS, self.today, day) or self.used_up(STRANGERS, self.this_hour, hour)


meter = Meter()


class Call:
    """Who pays for a call, and how much of it is counted so far."""

    def __init__(self, who: Optional[str], fees: int, rule: Rule) -> None:
        self.who, self.counted, self.rule = who, -fees, rule
        self.spent = self.reserved = 0
        self.careful = who is not None and meter.missing >= CRASHES
        self.arguments: Optional[bytes] = None

    def start(self, args: tuple, encoded: bytes) -> bool:
        """Whether a careful call may start after its wait: another one may have used what `allow` lets in once."""
        self.arguments = encoded
        return self.who == STRANGERS or _known(self.rule, args)

    def charge(self, cycles: int) -> None:
        now = basilisk.ic.performance_counter(1)
        spent = int((now - self.counted) * meter.scale) + cycles
        self.counted = now
        self.spent += spent
        meter.pay(spent)
        meter.count(self.who, spent)

    def reserve(self, cycles: int) -> None:
        if self.who:
            meter.reserved[self.who] = meter.reserved.get(self.who, 0) + cycles - self.reserved
            if not meter.reserved[self.who]:
                del meter.reserved[self.who]
            self.reserved = cycles

    def wait(self) -> None:
        """Others are let in before this call ends, so what it may still cost is reserved."""
        self.reserve(self.rule.largest or RESERVE)

    def end(self, crashed: bool) -> None:
        if crashed:
            meter.crashed.append(self.who)
        else:
            self.charge(0)
            if self.reserved:
                self.rule.largest = max(self.rule.largest, self.spent)
        self.reserve(0)


def own_work(parent: Optional[Call], timer: bool) -> Call:
    """What the canister does by itself; a timer's work is charged to whoever's call set it."""
    if parent is None:
        return Call(None, TIMER if timer else RUN, Rule())
    return Call(parent.who, TIMER, parent.rule)


def _from_canister() -> bool:
    return len(str(basilisk.ic.caller())) == 27


def _rule(method: str) -> Rule:
    return getattr(_methods.get(method), "_limits", None) or Rule()


def _fees(size: int) -> int:
    return RUN + (0 if _from_canister() else RECEIVE + RECEIVE_BYTE * size)


def read_arguments(method: str, size: int, entering: bool) -> Union[bool, str]:
    """Whether the arguments are read before `admit`, or why the message is refused without reading them."""
    rule = _rule(method)
    if basilisk.ic.is_controller(basilisk.ic.caller()) or (rule.query and not rule.allow and _from_canister()):
        return False
    if not (rule.allow or rule.strangers):
        return f"Only controllers may call {method}."
    if size > rule.max_bytes:
        return f"{method} takes at most {rule.max_bytes} bytes."
    return rule.arguments > 0 or (rule.strangers and not entering)


def _known(rule: Rule, args: tuple) -> bool:
    try:
        return rule.allow is not None and rule.allow(*args[: rule.arguments]) is True
    except Exception:
        return False


def _judge(method: str, rule: Rule, args: tuple) -> tuple:
    """Who pays for the call, and why it is refused ('' when it is not)."""
    caller = basilisk.ic.caller()
    if basilisk.ic.is_controller(caller) or (rule.query and not rule.allow and _from_canister()):
        return None, ""
    if _known(rule, args):
        if rule.tc_per_caller_per_day is None:
            return None, ""
        who = str(caller)
        full = meter.used_up(who, meter.callers.get(who, 0), _cycles(rule.tc_per_caller_per_day))
        return who, "You have used up today's limit. Try again tomorrow." if full else ""
    if not rule.strangers:
        return None, f"You may not call {method}."
    return STRANGERS, "The limit for new callers is used up. Try again later." if meter.strangers_wait() else ""


def admit(method: str, size: int, args: tuple, balance: int = 0, new_canister: int = 0) -> Union[Call, str]:
    """The call to count on, or why it is refused. Only an update gives the balance and the price of a new
    canister, and only there counts are kept."""
    now = basilisk.ic.time()
    meter.turn(now)
    if new_canister:
        meter.scale = new_canister / NEW_CANISTER
        meter.look(balance, now)
    rule = _rule(method)
    who, refusal = _judge(method, rule, args)
    return refusal or Call(who, _fees(size), rule)


def refused(size: int) -> None:
    """A canister that brought cycles pays for its refusal. Nobody is charged for it, because no limit stops it."""
    cost = int((_fees(size) + RUN + basilisk.ic.performance_counter(1)) * meter.scale)
    meter.pay(cost - basilisk.ic.msg_cycles_accept128(cost))
