# Randomness in a basilisk canister

| What | Where its numbers come from |
|---|---|
| `os.urandom`, `secrets`, `uuid.uuid4`, `random.SystemRandom` | The canister's cryptographic generator (ChaCha, in the WASI polyfill), seeded with all 32 bytes of the management canister's `raw_rand`. Use these for keys, tokens, nonces and ids that must not be guessed. |
| `random` (`random.random`, `randint`, `choice`, `Random()`) | A Mersenne Twister, seeded with 32 bytes drawn from the cryptographic generator once that is seeded; `raw_rand`'s bytes key that generator alone, and no Python object holds them. Fine for sampling and games, not for secrets: enough of its output gives away the rest of its own output. `random.seed(x)` uses all of `x` and gives the same numbers as CPython for the same int. |

## Before the generator is seeded

`raw_rand` is a call to another canister, which `init` and `post_upgrade` cannot make. So the generator is seeded just
after them, a few rounds later, after every install and every upgrade alike: an upgrade starts with a new heap.

Until then `os.urandom`, `secrets`, `uuid.uuid4` and `random.SystemRandom` raise `RuntimeError` ("random bytes are not
available yet"), rather than hand out bytes anyone could foresee. So:

- Do not create a secret in `init` or `post_upgrade`. Create it in the first update that needs it.
- A method that draws random bytes can fail in the first moments after an install or upgrade. Callers may retry.

`random` itself does not raise: it uses the fixed seed 0 until then, and so does a `random.Random()` made then.

## Queries

A query keeps nothing it changes, and that includes the state of the generators. Every query starts from the state
the last update left, so two queries in a row draw the same bytes, `uuid.uuid4()` included, until an update draws.
Draw in an update when the value must differ from call to call.
