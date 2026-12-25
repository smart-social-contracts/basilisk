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

### Fixed

- A recursive value deeper than 8 levels arrives whole, in replies and in outgoing calls. From v0.8.45 to v0.17.0,
  typed encoding stopped after 16 nested types and left the deeper part of the value out, without an error: a record
  that holds itself (`child: Opt["Node"]`) lost everything below its 8th level, and the recursive `Value` in a realm's
  GGG replies lost what lay deeper than about 4 to 8 levels, depending on the method. A canister that stored or
  forwarded such a value may hold it without those levels.
