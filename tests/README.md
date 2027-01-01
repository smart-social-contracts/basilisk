# Basilisk Test Suite

## Overview

The test suite is split into three workflows based on **where** they run:

| Workflow | File | Runs on | Trigger |
|---|---|---|---|
| **IC Tests** | `test-shell.yml` | Local icp-cli replica | PR and push to main (via `test-all.yml`), manual |
| **Local Tests** | `test-integration.yml` | Local icp-cli replica | PR and push to main (via `test-all.yml`), manual |
| **Upgrade Test** | `test-upgrade.yml` | Local icp-cli replica | PR and push to main (via `test-all.yml`), manual |

On pull requests and on push to main, `test-all.yml` runs the canister
template build first (`build-cpython-wasm.yml`), then every suite on that
template. The template is built whenever its sources
(`scripts/template_sources_hash.sh`) differ from those of the published
template; otherwise the published one is reused. Only `test-all.yml` on main
publishes a template to the rolling `cpython-wasm-3.13.0-ic1` release, and only
after all suites pass on it, with `template-sources.txt` recording the sources.
No suite needs a secret or a live canister.

## IC Tests (`test-shell.yml`)

Tests Basilisk CDK runtime features against the test canister (`tests/test_canister`), built
from the checked-out sources and installed on a local network that each shard starts.

Toolkit-specific IC tests (tasks, wallet, fx, crypto, vetkeys) live in [ic-basilisk-toolkit](https://github.com/smart-social-contracts/ic-basilisk-toolkit).

**Test files** (in `tests/`):

| Shard | Files | What it covers |
|---|---|---|
| shell | `test_shell.py` | Shell exec, Candid parsing, one-shot/file/pipe/watch modes |
| filesystem | `test_filesystem.py` | memfs operations, file persistence |
| guards | `test_guards.py` | Guard metadata extraction, controller-only access |

**How a shard runs:**
- It builds the canister on this run's template (`test-all.yml`) or the published one (run by hand)
- It makes a throwaway `ci-controller` identity before starting the network, so the network gives it
  cycles, and deploys the canister with it: that identity is the controller the tests call as.
  `test_guards.py` makes its own non-controller identity for the rejection tests.
- Each shard has a 20-minute timeout

**Running locally** (from the repository root; uses your default icp identity, which becomes the
canister's controller):
```bash
pip install -e ".[test]"
export ICP_PROJECT_ROOT=$PWD/tests/test_canister   # icp finds the test canister's network here
icp network start -d
icp deploy shell_test
export BASILISK_TEST_CANISTER=$(icp canister status shell_test --id-only)
PYTHONPATH=. python -m pytest tests/test_shell.py -v
icp network stop
```
`BASILISK_TEST_NETWORK` defaults to `local`. Unset `ICP_PROJECT_ROOT` before running the Local Tests
below: it would point their `icp` calls at this project instead of each fixture's.

## Local Tests (`test-integration.yml`)

Tests canister compilation and API correctness for 42 example canisters on a local icp-cli replica.

**Architecture:** build-once + deploy-only.
1. A single runner builds all example WASMs via `scripts/build_all_wasms.py`
2. Pre-built WASMs are uploaded as a GitHub artifact
3. Seven test shards download the WASMs, deploy via `icp canister install --wasm`, and run tests

**Test files** (in `tests/integration/`):

| Shard | Examples |
|---|---|
| simple-a | counter, query, update, date, primitive_types, annotated_tests, blob_array, bytes, complex_init, complex_types |
| simple-b | guard_functions, filesystem, generators, timers, inspect_message, ic_api, imports, key_value_store, keywords, null_example |
| simple-c | manual_reply, simple_erc20, simple_user_accounts, principal, call_raw, init, optional_types, list_of_lists, tuple_types |
| advanced | stable_memory, stable_structures, stdlib, randomness, rejections, outgoing_http_requests, init_and_post_upgrade_recovery |
| multi-canister | cycles, heartbeat, management_canister, notify_raw, service |
| motoko | 12 Motoko interop examples (calc, counter, echo, etc.) |
| sandbox | subinterpreter (isolated subinterpreter sandbox) |

**Example fixtures** are in `tests/fixtures/`. Each fixture has an `icp.yaml` and Python source files.

**Running locally:**
```bash
pip install -e .
python -m basilisk install-icp-extension
icp network start --clean -d

# Build all WASMs (slow, ~minutes):
python scripts/build_all_wasms.py

# Run one shard:
BASILISK_PREBUILT_WASMS=1 pytest tests/integration/test_counter.py -v
```

## Upgrade Test (`test-upgrade.yml`)

Tests decentralized canister upgrades using the IC chunked code upload API (`upload_chunk` + `install_chunked_code`), and verifies that `StableBTreeMap` data persists across upgrades.

**Fixture:** `tests/fixtures/upgrade_test/` — three canisters:
- `controller` — orchestrates the upgrade via management canister calls
- `target` — starts as v1, gets upgraded to v2
- `target_v2` — built separately to produce the v2 WASM

**Test flow** (`test_upgrade.sh`):
1. Deploy v1, insert StableBTreeMap data
2. Upload v2 WASM in chunks via the controller canister
3. Execute chunked upgrade
4. Verify version changed AND all data persisted

## Other Workflows

| Workflow | File | Purpose |
|---|---|---|
| **Build CPython WASM** | `build-cpython-wasm.yml` | Builds CPython 3.13 + canister template for wasm32-wasip1 (artifacts only; `test-all.yml` publishes) |
| **Benchmark** | `benchmark.yml` | Manual: performance benchmarks |
| **Release** | `release.yml` | Manual, from main: tag a version bump, then `release-build.yml` builds every asset from the tag, runs the upgrade and local suites on its template, and stages only what it built; draft release with `checksums.txt` |
| **Release Rehearsal** | `release-rehearsal.yml` | PRs that change the release path, manual: `release-build.yml` without the tag and the draft; the staged release is the `release` artifact |
| **Verify release signature** | `release-verify.yml` | On publish (after signing): check the signature and that `checksums.txt` lists every asset, upload the signed wheel/sdist to PyPI, smoke test |

## Directory Structure

```
tests/
  conftest.py              # Shared fixtures for IC tests
  test_*.py                # IC test files (3 shards)
  test_canister/           # Shell test canister source + icp.yaml
  integration/
    conftest.py            # Shared fixtures for local tests
    test_*.py              # Local test files (42 examples)
  fixtures/
    upgrade_test/          # Upgrade test fixture
    <example_name>/        # One dir per example canister
```
