# Basilisk Agent Interface

- **Size:** max 648 files and 47,837 lines of code in the whole repo. Files are all files in git. Lines are code and tests, without blank lines, comments, lockfiles and generated files.

Basilisk canisters expose two standardized endpoints for AI agents.

## `__browse__` — Read-only data access (query, controller-only, free, instant)

```bash
icp canister call <canister> __browse__ '("{\"action\": \"<action>\", ...}")'
```

| Action | Params | Returns |
|--------|--------|---------|
| `schema` | — | `{"stable_maps": {...}, "stable_sets": {...}, "stable_vecs": {...}}` |
| `len` | `map`/`set`/`vec` | `{"result": <int>}` |
| `keys` | `map`/`set`, `limit?`, `offset?` | `{"result": [...], "total": <int>}` |
| `get` | `map` + `key`, or `vec` + `key` (index) | `{"result": <value>}` |
| `items` | `map`/`set`/`vec`, `limit?`, `offset?` | `{"result": [...], "total": <int>}` |

Default limit: 100. Max: 10000. All responses are JSON.

## `__shell__` — Python execution (update, controller-only)

```bash
icp canister call <canister> __shell__ '("print(1 + 1)")'
```

Full CPython exec. Per-principal namespace persistence. `ic` and `basilisk` pre-injected.

## Discovery flow

1. `__get_candid_interface_tmp_hack` → `.did` with all method signatures
2. `__browse__` `schema` → stable structure names, types, memory IDs
3. `__browse__` `keys`/`get`/`items` → actual data

## Enabling

```python
__basilisk_features__ = ["shell", "browse"]
```

Both auto-injected at build time. Define your own `__shell__`/`__browse__` to override defaults.
