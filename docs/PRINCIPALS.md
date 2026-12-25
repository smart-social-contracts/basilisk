# Principals from text

On the canister, `Principal.from_str(text)` and `Principal(text)` keep the text as given and check nothing, so that
principals stored as text always load. `Principal.from_text(text)` checks it: it takes only a principal's canonical
text and raises `ValueError` for anything else. Use `from_text` for text that comes from a caller.

The canonical text of a principal is its bytes after a 4-byte CRC32 checksum (big-endian), in lowercase base32 without
padding, in groups of five characters joined by dashes. A principal has at most 29 bytes, so its text has at most 63
characters. `from_text` refuses text that is empty, longer than 63 characters, has other characters (uppercase letters,
spaces), has a wrong checksum, holds more than 29 bytes, or is spelled another way (dashes missing or misplaced, bits
left over at the end). A value that is not a `str` raises `TypeError`. The host-side `basilisk` package has the same
`from_text`, with the same messages.

| Text | `from_text` |
| --- | --- |
| `2vxsx-fae` (the anonymous principal) | accepted |
| `aaaaa-aa` (the management canister) | accepted |
| `2VXSX-FAE`, ` 2vxsx-fae` | `ValueError`: only lowercase letters, digits 2-7 and dashes are allowed |
| `2vxsxfae`, `2vxs-xfae` | `ValueError`: not in canonical form |
| `bw6ia-hibai-bq` | `ValueError`: wrong checksum |
| `""` | `ValueError`: empty |

Two principals are equal when their texts are equal, as before: `Principal.from_str("2VXSX-FAE")` is not equal to the
anonymous principal, though its `.bytes` are the same.

## In calls to other canisters

The arguments of a call to another canister go out from their declared Candid types when the service declares them
(as the ICRC, XRC and management canister classes in `basilisk.canisters` do). Otherwise, and when that encoding fails,
they are written in Candid text, which writes a principal only in its canonical text. Text in capitals is written in
lowercase, since Candid reads principal text in either case. A principal with other text, or with more than 29 bytes,
makes the call fail with "Failed to encode the call's arguments to Candid", which ends the message. To refuse a caller's bad text with an error of your own, check it with `from_text` before the call.
