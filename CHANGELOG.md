# Changelog

Notable changes to ic-basilisk. Releases before 0.15.2 are described on their GitHub release pages.

## 0.15.2 (unreleased)

### Changed

- Text passes between Python and the canister whole. A NUL character no longer cuts a string short on its way out:
  in replies, outgoing call arguments, call targets and method names, `ic.candid_encode` and Cedar policies. Python
  source or a module name that holds a NUL is refused with `ValueError`.
