import basilisk
from basilisk import (
    Async,
    blob,
    CallResult,
    ic,
    null,
    Principal,
    query,
    Record,
    Service,
    service_query,
    update,
    Variant,
)


class User(Record):
    id: Principal
    username: str


class Status(Variant, total=False):
    WaitingOn: Principal
    Online: null
    Offline: null


@query
def principal_return_type() -> Principal:
    return Principal.from_str('aaaaa-aa')


@query
def principal_param(principal: Principal) -> Principal:
    return principal


@query
def principal_in_record() -> User:
    return {
        'id': Principal.from_str('aaaaa-aa'),
        'username': 'lastmjs'
    }


@query
def principal_in_variant() -> Status:
    return {
        'WaitingOn': Principal.from_str('aaaaa-aa')
    }


@query
def principal_from_hex(principal_hex: str) -> Principal:
    return Principal.from_hex(principal_hex)


@query
def principal_from_text(principal_text: str) -> Principal:
    return Principal.from_str(principal_text)


@query
def principal_from_blob(principal_bytes: blob) -> Principal:
    return Principal(principal_bytes)


@query
def principal_to_hex(principal: Principal) -> str:
    return principal.hex


@query
def principal_to_text(principal: Principal) -> str:
    return principal.to_str()


@query
def principal_to_blob(principal: Principal) -> blob:
    return principal.bytes


@query
def principal_self_authenticating(public_key: blob) -> Principal:
    return Principal.self_authenticating(public_key)


@query
def principal_from_text_checked(principal_text: str) -> str:
    try:
        return Principal.from_text(principal_text).to_str()
    except ValueError as e:
        return f"ValueError: {e}"


@query
def principal_from_str_text(principal_text: str) -> str:
    return Principal.from_str(principal_text).to_str()


@query
def principal_from_text_not_str() -> str:
    try:
        Principal.from_text(b"aaaaa-aa")
    except TypeError:
        return "TypeError"
    return "no error"


def _leb(n):
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def _text_path(value):
    """What the call path's text encoding writes for one argument."""
    raw = basilisk._ServiceCall(ic.id(), "m", (value,))._raw_args
    return "refused" if raw is None else raw


@query
def text_path_principal(principal_text: str) -> str:
    raw = _text_path(Principal.from_str(principal_text))
    if raw == "refused":
        return raw
    try:
        id_bytes = Principal.from_text(principal_text.lower()).bytes
    except ValueError:
        return "other"
    expected = b"DIDL\x00\x01\x68\x01" + _leb(len(id_bytes)) + id_bytes
    return "sent whole" if raw == expected else "other"


@query
def text_path_principal_of_30_bytes() -> str:
    raw = _text_path(Principal(bytes(30)))
    return raw if raw == "refused" else "other"


@query
def text_path_func(method: str) -> str:
    raw = _text_path((Principal.from_str("aaaaa-aa"), method))
    if raw == "refused":
        return raw
    name = method.encode()
    # One func value (the text encoding marks a func type without annotations as query).
    expected = b"DIDL\x01\x6a\x00\x00\x01\x01\x01\x00\x01\x01\x00" + _leb(len(name)) + name
    return "sent whole" if raw == expected else "other"


@query
def text_path_record_field(field_name: str) -> str:
    raw = _text_path({field_name: True})
    if raw == "refused":
        return raw
    h = 0
    for b in field_name.encode():
        h = (h * 223 + b) % 2**32
    expected = b"DIDL\x01\x6c\x01" + _leb(h) + b"\x7e\x01\x00\x01"
    return "sent whole" if raw == expected else "other"


class ThisCanister(Service):
    @service_query
    def principal_param(self, principal: Principal) -> Principal:
        ...


@update
def call_with_principal_text(principal_text: str) -> Async[str]:
    result: CallResult[Principal] = yield ThisCanister(ic.id()).principal_param(
        Principal.from_str(principal_text)
    )
    return "called" if result.Err is None else "rejected"
