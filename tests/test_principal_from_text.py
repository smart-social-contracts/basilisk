"""Principal.from_text in the host-side basilisk package takes only a principal's canonical text."""

import zlib
import base64

import pytest

from basilisk.compiler.custom_modules.principal import Principal


def text_of(raw):
    blob = (zlib.crc32(raw) & 0xFFFFFFFF).to_bytes(4, "big") + raw
    s = base64.b32encode(blob).decode().lower().rstrip("=")
    return "-".join(s[i:i + 5] for i in range(0, len(s), 5))


@pytest.mark.parametrize("text,raw", [
    ("2vxsx-fae", b"\x04"),
    ("aaaaa-aa", b""),
    (text_of(bytes(range(1, 30))), bytes(range(1, 30))),
])
def test_canonical_text_is_taken(text, raw):
    p = Principal.from_text(text)
    assert p.bytes == raw and p.to_str() == text


@pytest.mark.parametrize("text,reason", [
    (text_of(bytes(range(1, 31))), "longer than 63 characters"),
    (text_of(bytes(range(1, 36))).replace("-", ""), "more than 29 bytes"),
    ("bw6ia-hibai-bq", "wrong checksum"),
    ("2VXSX-FAE", "only lowercase letters"),
    ("2vxsxfae", "not in canonical form"),
    ("2vxs-xfae", "not in canonical form"),
    ("2vxsx-fae-", "not in canonical form"),
    (" 2vxsx-fae", "only lowercase letters"),
    ("2vxsx-fae ", "only lowercase letters"),
    ("", "empty"),
    ("-", "shorter than its checksum"),
])
def test_other_text_is_refused(text, reason):
    with pytest.raises(ValueError, match="invalid principal text: .*" + reason):
        Principal.from_text(text)


@pytest.mark.parametrize("value", [b"2vxsx-fae", None, 4])
def test_only_str_is_taken(value):
    with pytest.raises(TypeError):
        Principal.from_text(value)


def test_from_str_is_unchanged():
    assert Principal.from_str("2vxsx-fae").bytes == b"\x04"
