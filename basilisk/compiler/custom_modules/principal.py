# The Principal code is taken from https://github.com/rocklabs-io/ic-py/blob/main/ic/principal.py

# MIT License

# Copyright (c) 2021 Rocklabs

# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:

# The above copyright notice and this permission notice shall be included in all
# copies or substantial portions of the Software.

# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.

# principal type: https://github.com/dfinity/ic-types/blob/main/src/principal.rs

import zlib
import math
import base64
import hashlib
from enum import Enum

from typing import Union

CRC_LENGTH_IN_BYTES = 4
HASH_LENGTH_IN_BYTES = 28
MAX_LENGTH_IN_BYTES = 29


_BASE32 = "abcdefghijklmnopqrstuvwxyz234567"
_TEXT_CHARS = frozenset(_BASE32 + "-")


def _base32_decode(digits: str) -> bytes:
    """Lowercase base32 without padding; bits left over at the end are dropped."""
    buf = 0
    bits = 0
    out = bytearray()
    for c in digits:
        buf = (buf << 5) | _BASE32.index(c)
        bits += 5
        if bits >= 8:
            bits -= 8
            out.append((buf >> bits) & 0xFF)
    return bytes(out)


class PrincipalClass(Enum):
    OpaqueId = 1
    SelfAuthenticating = 2
    DerivedId = 3
    Anonymous = 4
    # Unassigned


class Principal:
    def __init__(self, bytes: bytes = b""):
        self._len = len(bytes)
        self._bytes = bytes
        self.hex = str(self._bytes.hex()).upper()
        self._isPrincipal = True

    @staticmethod
    def management_canister():
        return Principal()

    @staticmethod
    def self_authenticating(pubkey: Union[str, bytes]):
        if isinstance(pubkey, str):
            pubkey = bytes.fromhex(pubkey)
        hash_ = hashlib.sha224(pubkey).digest()
        hash_ += bytes([PrincipalClass.SelfAuthenticating.value])
        return Principal(bytes=hash_)

    @staticmethod
    def anonymous():
        return Principal(bytes=b"\x04")

    @property
    def len(self):
        return self._len

    @property
    def bytes(self):
        return self._bytes

    @property
    def isPrincipal(self):
        return self._isPrincipal

    @staticmethod
    def from_str(s: str):
        s1 = s.replace("-", "")
        pad_len = math.ceil(len(s1) / 8) * 8 - len(s1)
        b = base64.b32decode(s1.upper().encode() + b"=" * pad_len)
        if len(b) < CRC_LENGTH_IN_BYTES:
            raise Exception("principal length error")
        p = Principal(bytes=b[CRC_LENGTH_IN_BYTES:])
        if not p.to_str() == s:
            raise Exception("principal format error")
        return p

    @staticmethod
    def from_text(text: str):
        """The principal whose canonical text is `text`: lowercase base32 in
        groups of five joined by dashes, a CRC32 checksum that matches, and
        at most 29 bytes. Any other text raises ValueError."""
        if not isinstance(text, str):
            raise TypeError(f"principal text must be str, not {type(text).__name__}")
        if not text:
            raise ValueError("invalid principal text: empty")
        if len(text) > 63:
            raise ValueError("invalid principal text: longer than 63 characters")
        if not _TEXT_CHARS.issuperset(text):
            raise ValueError(
                "invalid principal text: only lowercase letters, digits 2-7 and dashes are allowed"
            )
        blob = _base32_decode(text.replace("-", ""))
        if len(blob) < CRC_LENGTH_IN_BYTES:
            raise ValueError("invalid principal text: shorter than its checksum")
        raw = blob[CRC_LENGTH_IN_BYTES:]
        if len(raw) > MAX_LENGTH_IN_BYTES:
            raise ValueError("invalid principal text: more than 29 bytes")
        if int.from_bytes(blob[:CRC_LENGTH_IN_BYTES], "big") != zlib.crc32(raw) & 0xFFFFFFFF:
            raise ValueError("invalid principal text: wrong checksum")
        p = Principal(bytes=raw)
        if p.to_str() != text:
            raise ValueError("invalid principal text: not in canonical form")
        return p

    @staticmethod
    def from_hex(s: str):
        return Principal(bytes.fromhex(s.lower()))

    def to_str(self):
        checksum = zlib.crc32(self._bytes) & 0xFFFFFFFF
        b = b""
        b += checksum.to_bytes(CRC_LENGTH_IN_BYTES, byteorder="big")
        b += self.bytes
        s = base64.b32encode(b).decode("utf-8").lower().replace("=", "")
        ret = ""
        while len(s) > 5:
            ret += s[:5]
            ret += "-"
            s = s[5:]
        ret += s
        return ret

    def to_account_id(self, sub_account: int = 0):
        return AccountIdentifier.new(self, sub_account)

    def __repr__(self):
        return "Principal(" + self.to_str() + ")"

    def __str__(self):
        return self.to_str()


class AccountIdentifier:
    def __init__(self, hash: bytes) -> None:
        assert len(hash) == 32
        self._hash = hash

    def to_str(self):
        return "0x" + self._hash.hex()

    def __repr__(self):
        return "Account(" + self.to_str() + ")"

    def __str__(self):
        return self.to_str()

    @property
    def bytes(self) -> bytes:
        return self._hash

    @staticmethod
    def new(principal: Principal, sub_account: int = 0):
        sha224 = hashlib.sha224()
        sha224.update(b"\x0Aaccount-id")
        sha224.update(principal.bytes)

        sub_account = sub_account.to_bytes(32, byteorder="big")  # type: ignore
        sha224.update(sub_account)  # type: ignore
        hash = sha224.digest()
        checksum = zlib.crc32(hash) & 0xFFFFFFFF
        account = checksum.to_bytes(CRC_LENGTH_IN_BYTES, byteorder="big") + hash
        return AccountIdentifier(account)
