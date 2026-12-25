# Changelog

Notable changes to ic-basilisk. Releases before 0.15.2 are described on their GitHub release pages.

## 0.15.2 (unreleased)

### Changed

- Text passes between Python and the canister whole. A NUL character no longer cuts a string short on its way out:
  in replies, outgoing call arguments, call targets and method names, `ic.candid_encode` and Cedar policies. Python
  source or a module name that holds a NUL is refused with `ValueError`.
- A conversion between Python and Candid that cannot be made is an error where it used to give a default:
  - an int that does not fit nat8 to nat32 or int8 to int32, a stable-memory offset or length, a performance counter or
    a memory id (it wrapped around);
  - `bool(x)` raising (it was False);
  - a cycles amount or payment that is not a non-negative int (0 cycles were sent);
  - arguments that cannot be encoded (the call went out with fewer or empty arguments);
  - a reply that cannot be decoded, which is now the call's `Err` (it was `None`, or the raw bytes);
  - `ic.candid_encode` failing (it returned empty bytes);
  - a Cedar context that is neither str nor None (it counted as no context).
- Calls carry more than 2^64 cycles when asked to (`with_cycles128`, `call_raw128`); the amount used to become 0.
- Decoding has limits, for call arguments, replies and `ic.candid_decode`: decoding work of at most 20 of candid's cost
  units per byte of the message (at least 10,000, at most 12 million), 256 levels of nesting, 1,000 types and 64 KiB
  of type table. Every 2 MiB message of up to 5.7 units per byte passes; lists of one-field records or bare variants
  pass up to about 0.6 MB. A message over a limit is refused: an argument traps; a reply arrives as the call's `Err`,
  where one too deep used to trap the callback and one too large could run it to the instruction limit; and
  `ic.candid_decode` raises `ValueError` where it trapped. See `docs/CANDID_DECODING_LIMITS.md`.
- A record or variant that arrives without its declared type (in a reply, an extra argument, or a value of another
  type) is found through an index of the canister's type definitions built once. Each such value used to cost a pass
  over all of them: a thousand records in a 1 KB message cost 6 B instructions in a canister with 180 record types.
- A nat or int is built directly, or from its decimal digits, instead of by compiling `int('...')` for each one: a list
  of 10,000 small nats takes 75 M instructions instead of 1.75 B. A nat or int longer than 2,048 bytes is refused
  before candid decodes it, which takes time that grows with the square of its length (a single nat of 100 KB ran a
  method to the instruction limit); 2,048 bytes hold more than the 4,300 digits Python makes an int from, so nothing
  that worked is refused.
- The nats and ints of a message that are longer than 64 bytes may take 64 KiB together; a message of 970 nats of
  4,300 digits cost 33 B instructions, now refused, while 32 of them pass (1.1 B). Balances and indexes are far
  shorter and are not affected.
- `canister_balance128`, `msg_cycles_available128`, `msg_cycles_refunded128` and `msg_cycles_accept128` return their
  full 128-bit value; they were cut to 64 bits, and `msg_cycles_accept128` took at most 2^64 - 1.
- The lookups built from a canister's type definitions are built at the end of `init` and `post_upgrade`. Built on
  first use, they were rebuilt by every query until an update had run: about 67 M instructions per query with a
  realm's 729 type definitions.
- A file that cannot be restored from stable memory after an upgrade is reported in the canister log, with its name
  and the reason; it was skipped without a word.
- When a method's result cannot be converted to its Candid type, the reject message names the result's type, never its
  content. It printed the whole result, so fields the declared type leaves out and other users' entries in a list
  went back to the caller.
- `os.urandom`, `secrets`, `uuid.uuid4` and `random.SystemRandom` take their bytes from a cryptographic generator
  seeded with all 32 bytes of `raw_rand`, and raise `RuntimeError` until it is seeded, a few rounds after init and
  after every upgrade. Before, `os.urandom` returned zeros, and `secrets` and `uuid4` came from a Mersenne Twister
  that started from seed 0 and was then seeded with 32 bits of `raw_rand`, so their values could be worked out.
  `random` is seeded with 32 bytes drawn from that generator, `random.seed` uses the whole seed,
  `random.Random()` seeds from `os.urandom`, a `raw_rand` that fails is asked
  again, and `secrets.token_urlsafe` gives URL-safe text (it gave `+` and `/`). `os.urandom` gives at most 64 MiB at
  a time (`ValueError` beyond, `MemoryError` when the bytes cannot be allocated), and the `secrets.token_*`
  functions take `None` as their default size, as in CPython. See `docs/RANDOMNESS.md`, which also says why two
  queries in a row draw the same bytes.
- An `ic` function given an argument it cannot use raises a Python exception the code can catch, where it trapped:
  `ic.candid_encode` or `ic.is_controller` given text that is not UTF-8 (a lone surrogate, for example) raises
  `ValueError`, a cycles amount that is not an int raises `TypeError`, and so on for `candid_decode`, `notify_raw`,
  `reject`, `reply_raw`, `set_certified_data`, the stable-memory functions, `performance_counter` and the timers.
  `ic.trap` still ends the message whatever it is given, and `is_controller` never answers yes to an argument it
  cannot read: uncaught in `inspect_message`, the exception still refuses the message.
- A timer releases its callback, and whatever the callback holds, once it has run or when it is cleared; an interval
  keeps its own until it is cleared. Every callback used to stay in `__main__` as `_timer_cb_N` for the life of the
  canister, so each `ic.set_timer` kept its closure in memory for good.
- `Principal.from_text(text)` is new: it takes only a principal's canonical text (lowercase base32 in groups of five
  joined by dashes, a matching checksum, at most 29 bytes) and raises `ValueError` for anything else, on the canister
  and in the host-side `basilisk` package. `Principal.from_str` and `Principal(text)` still keep any text unchecked.
  See `docs/PRINCIPALS.md`.
- The arguments of a call to another canister that has no declared argument types are written in Candid text with
  every name quoted: a record field, a variant case and a func's method name each stay one label or one text,
  whatever characters they hold, and a field named like a keyword (`type`) can be sent. A principal goes out only in
  its canonical text (text in capitals, which Candid also reads, is written in lowercase): other text, or more than 29
  bytes, makes the call fail ("Failed to encode the call's arguments to Candid") instead of being written as given. A value of a type the text encoding does not know raises
  `TypeError` there; it used to be written as `str()` of the value.
- The build stops with an error that names the method for a guard the canister would not run: a `guard=` that is not
  the plain name of a function (`guard=auth.only_owner`, `guard=require("admin")`), decorator arguments passed with
  `**`, and any guard on `@init`, `@post_upgrade`, `@pre_upgrade`, `@heartbeat` or `@inspect_message`. Such a guard
  was left out without a word, and the method or hook ran for every caller. `guard=None` still means no guard.
- In a project of several canisters under one `src/`, a canister's methods and hooks (their kind, guard, arguments
  and result) come from its own directory alone; the other canisters' files only resolve types. A method defined
  inside an `if`, `try` or `with` block could take its metadata from another canister's method of the same name,
  without its guard. One name defined twice in a canister with a different guard or kind stops the build, and so do
  a lifecycle hook defined twice (the last one replaced the others) and a method or hook defined inside a class or
  another function (it was exported under its bare name, which the canister then looked up among its globals).
- Releases are signed. A release carries `checksums.txt` with a detached signature by the release key, and the wheel
  and sdist reach PyPI only from `release-verify.yml`, which checks the signature again, downloads only the files
  `checksums.txt` lists, compares their sha256 and runs in the `pypi` environment. `publish.yml`, which uploaded with a
  token what it had just built, and `upload-to-deployer.yml` are gone.
- The template build installs fixed tools: WASI SDK 25 and 24 (for CPython) checked by sha256, Rust 1.99.1, wasi2ic
  0.2.16 with its lock file, and the template's own `Cargo.lock` (`--locked`). An unused wasm-opt download is gone.
- The CPython source is checked against the commit of its tag (v3.13.0, 60403a54), after a clone and for a cached tree.
- Workflow inputs reach their scripts through the environment, not by `${{ }}` in the script, and the security audit
  runs with a read-only token and a fixed cargo-audit.
- CI installs icp-cli 1.11.0, its installer checked by sha256 (it took whatever release was latest).

### Fixed

- The built-in `__browse__` (`__basilisk_features__ = ["browse"]`) answers controllers only, as since 0.16.0. On the
  0.15 line it was a public query that returned every key and value of the canister's stable structures.
- `basilisk.canisters.icrc` reads the `memo` of an index canister's transactions as bytes (`opt blob`), as the index
  sends it. It was declared `opt vec nat`, so every memo arrived as `None`.
- A recursive value deeper than 8 levels arrives whole, in replies and in outgoing calls. From v0.8.45 to v0.17.0,
  typed encoding stopped after 16 nested types and left the deeper part of the value out, without an error: a record
  that holds itself (`child: Opt["Node"]`) lost everything below its 8th level, and the recursive `Value` in a realm's
  GGG replies lost what lay deeper than about 4 to 8 levels, depending on the method. A canister that stored or
  forwarded such a value may hold it without those levels.
- `json.loads` reads a surrogate pair (`"\ud83d\ude00"`, which is how Python's `json.dumps` writes an emoji) as the one
  character it stands for. It gave two lone surrogates, so the text had two characters, and returning or sending it
  trapped. A lone surrogate stays, as in CPython; a `\u` escape without four hex digits is a `JSONDecodeError`.
- A `post_upgrade` hook that takes arguments receives them. Since v0.13.0 the build wraps the hook in a function that
  took none, so upgrading such a canister trapped with "takes 0 positional arguments" (through v0.17.0). A hook
  without arguments, as in all of our canisters, was not affected.
- In `post_upgrade`, the files a canister keeps in stable memory are restored before the user's hook runs. The hook ran
  first and found them missing (`os.listdir("/")` empty, a file written before the upgrade not there), although the
  same code works on a laptop.
