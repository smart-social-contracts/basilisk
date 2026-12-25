# Candid decoding limits

A basilisk canister decodes three kinds of Candid message: the arguments of its methods, the replies to the calls it
makes, and whatever it passes to `ic.candid_decode`. Each is decoded within the same limits, so that a message cannot
make the canister do much more work than its size suggests. The code is
`basilisk/compiler/cpython_canister_template/src/candid_limits.rs`.

## The limits

| Limit | Value | Why |
|---|---|---|
| Decoding work | 20 units per byte of the message, at least 10,000 and at most 12 million | Honest encodings cost 1 to 19 units per byte (table below); a few bytes cannot ask for millions of values. |
| Nesting | 256 levels | The canister's stack holds about 1,250. Honest data nests far less: ICRC-3 blocks 12 levels, ICRC index replies 9. |
| Types in the message's type table | 1,000 | A realm canister, our largest, has 284. |
| Size of the type table | 64 KiB | |
| One nat or int | 2,048 bytes on the wire | candid decodes these in time that grows with the square of their length; 2,048 bytes hold more than the 4,300 digits Python makes an int from. |
| Nats and ints longer than 64 bytes, together | 64 KiB per message | Without it, 970 nats of 2,041 bytes in a 2 MB message cost 33 B instructions; 32 of them cost 1.1 B. Balances, amounts and indexes are under 20 bytes. |

"Units" are candid's own cost units (`DecoderConfig::set_skipping_quota`): about one per byte of text or blob, 4 per
element of a `vec bool`, 7 or more per record field, and 4 per element of a `vec null`, whose elements take no bytes
at all.

## When a message exceeds a limit

| Message | What happens |
|---|---|
| Arguments of a method | The call traps, with the reason in the reject message. |
| Reply to a call the canister made | The call's result is `Err`, with the reason; the code after `yield` runs. Before 0.15.2 a reply too deep trapped the callback, and one too large could run it to the instruction limit. |
| `ic.candid_decode(data)` | `ValueError`, which the code can catch. |

The messages read "Decoding cost exceeds the limit", "Candid value nests deeper than 256 levels", "Candid message has
N types, more than 1000", "Candid type table is larger than 65536 bytes" or "Candid nat or int is longer than 2048
bytes" or "Candid nats and ints longer than 64 bytes take more than 65536 bytes together".

A nat or int of up to 2,048 bytes still has to fit Python's limit of 4,300 decimal digits (`sys.int_info`), as it did
before 0.15.2: the largest 4,300-digit number takes 2,041 bytes, and one of 2,048 bytes can have 4,315 digits, which
Python refuses with `ValueError`.

## What passes

Every message of up to 2 MiB passes whose encoding costs up to 5.7 units per byte: text, blobs, ordinary records,
and lists of numbers, bools or opts. Denser lists pass up to a smaller size: **honest lists of one-field records,
or of bare variants, pass up to about 0.6 MB.**

Measured with candid 0.10.23 (units) and on PocketIC with the 0.15.2 template (instructions, from the start of the
message to the start of the Python method, so decoding and conversion to Python):

| Message | Size | Units | Units per byte | Instructions |
|---|---|---|---|---|
| text, ASCII | 2 MB | 2.0 M | 1.0 | 24 M |
| text, 3-byte characters | 2 MB | 2.0 M | 1.0 | 118 M |
| blob | 2 MB | 2.0 M | 1.0 | |
| 10,000 records (nat64, text, principal, nat, bool) | 480 KB | 1.2 M | 2.5 | 0.99 B |
| 10,000 small nats | 20 KB | 50 k | 2.5 | 75 M |
| one nat of 4,300 digits | 2 KB | 2 k | 1.0 | 34 M |
| ICRC index `get_account_transactions`, 100 transactions | 10 KB | 38 k | 3.7 | |
| ICRC index `get_account_transactions`, 1,000 transactions | 99 KB | 375 k | 3.8 | |
| ICRC-3 `icrc3_get_blocks`, 2,000 blocks | 371 KB | 1.86 M | 5.0 | |
| ICRC-3 reply of the largest size, 2 MiB | 2 MiB | about 10.5 M | 5.0 | |
| `vec bool`, `vec nat` of small numbers | 1 MB | 4.0 M | 4.0 | 4.7 B (a `vec nat` of 1,000,000 zeros) |
| `vec opt T` | | | 5.0 | |
| list of records with one bool field, list of bare variants | | | 19 | |

## The most a message can cost

At the upper limit of 12 million units, the costliest messages are lists of tiny records or bare variants:

| Message | Instructions |
|---|---|
| 526,000 one-bool records, padded to 2 MB | 9.5 B |
| 526,000 bare variants, padded to 2 MB | 10.5 B |
| 631,000 one-bool records, not padded (0.63 MB) | 11.2 B |
| 631,000 bare variants, not padded (0.63 MB) | about 12.6 B |

That is under a third of the 40 B instructions an update may use, so more than 27 B remain for the method itself.
About 40% of it is candid's own decoding, which a later candid version can lower. A query stops at its own limit of 5 B
instructions before it gets that far.

Checking the shape of a message before candid reads it costs about 100 instructions per byte when the values have to
be walked (recursive types such as ICRC-3's `Value`, deep types, or a nat or int in a message over 2,048 bytes): 0.7 M
for an index page of 100 transactions, 39 M for 2,000 ICRC-3 blocks, 210 M for an ICRC-3 reply of 2 MB.

Messages that ask for much in few bytes are refused at once: a `vec null` of 10,000 elements is 11 bytes long, may
use 10,000 units and needs 40,000. Before 0.15.2 a `vec null` of 10 million elements, 13 bytes long, cost 25 B
instructions, and a single nat of 100 KB ran a method or a callback to the instruction limit.

## Related limits that are not decoding limits

- An `opt` or `vec` type alias that refers to itself (`Nest = Vec["Nest"]`) becomes `text` when it is a method's
  return type, so such a method cannot return its value. Wrap the recursion in a record instead
  (`class Node(Record): child: Opt["Node"]`), which works at any depth up to the nesting limit.
- Text with surrogates, which JSON writes as `\uD800` to `\uDFFF` escapes:
  - A pair (`"\ud83d\ude00"`, how Python's `json.dumps` writes an emoji) is read by `json.loads` as the one character
    it stands for. Before 0.15.2 it became two lone surrogates.
  - A lone surrogate (a single `"\ud800"`, sent on purpose) stays in the str, as in CPython. Storing it in a stable
    structure or writing it to a file raises `UnicodeEncodeError`, which can be caught.
  - In a reply, a lone surrogate ends the method after it has returned, where no `try` reaches: such text cannot be
    sent as Candid text. Check text that came from outside before you return it.
- `json.dumps` on the canister writes non-ASCII characters as they are, whatever `ensure_ascii` says. So
  `len(json.dumps(x))` counts characters, not bytes; a size limit in bytes needs `len(json.dumps(x).encode())`.
