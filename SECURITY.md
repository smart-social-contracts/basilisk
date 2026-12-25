# Security Policy

## Reporting Vulnerabilities and Verifying Releases

See [Security](https://github.com/smart-social-contracts#security) on the
organization page: how to report privately, the PGP key, and how to check a
release's signature.

A release's signature covers its `checksums.txt`. Every file listed there was
built in that release's own run of `release.yml` from the tagged commit, with
its hash recorded when it was built, except `recipe.hbs`, which is that commit's
file. The canister suites ran on that run's template. Nothing is copied from
another release. Releases up to v0.17.0 do not
meet this: their templates were copied from the unsigned
`cpython-wasm-3.13.0-ic1` release ([#83](https://github.com/smart-social-contracts/basilisk/issues/83)).

**Do NOT open a public GitHub issue for security vulnerabilities.**

## Supported Versions

| Version | Supported |
| ------- | --------- |
| Latest  | ✅        |
| < Latest | ❌       |

Only the latest release receives security updates. We recommend always using the latest version.

## Security Model

### What Basilisk Is

Basilisk compiles Python code into WebAssembly canisters that run on the Internet Computer (IC). It provides:

- A **build tool** that injects Python source into a pre-compiled Rust/WASM template
- A **runtime** (CPython interpreter embedded in WASM) that executes Python code on-chain
- **IC API bindings** for cross-canister calls, stable memory, timers, and cryptography
- A **shell** (`basilisk shell`) for interactive canister management

### Threat Model

**Trusted:**
- The canister controller(s) — they can execute arbitrary code via `__shell__`
- The IC subnet nodes — they execute canister code in consensus

**Untrusted:**
- External callers — any principal on the IC can call your canister's public endpoints
- Inter-canister call responses — callees can return arbitrary data or never respond

**Out of scope:**
- IC subnet compromise (Byzantine fault tolerance is the IC's responsibility)
- Node operator memory inspection (canister memory on standard subnets is visible to node operators — do not store secrets in canister state)

### Key Security Properties

1. **Access control is the developer's responsibility.** Basilisk provides `guard_against_non_controllers` and `ic.is_controller()`, but developers must apply guards to their endpoints. Endpoints without guards are callable by anyone.

2. **`__shell__` is an arbitrary code execution endpoint.** When enabled via `__basilisk_features__ = ["shell"]`, the built-in default is controller-only. Custom implementations MUST apply `guard_against_non_controllers` or equivalent. The built-in test canister and templates apply this guard by default.

3. **`__browse__` reads every stable structure.** When enabled via `__basilisk_features__ = ["browse"]`, the built-in default returns all keys and values in your canister's stable maps, sets, and vectors, so since 0.16.0 it is controller-only (`guard_against_non_controllers`); earlier versions served it as a public query. A custom `__browse__` replaces the built-in along with its guard: apply one yourself unless the data is meant to be public.

4. **Cross-canister calls are async and subject to interleaving.** Between `yield` points in async methods, other messages can execute and mutate state (TOCTOU). Implement per-caller locking for financial operations.

5. **`pre_upgrade` can trap if stable memory serialization exceeds instruction limits.** Monitor canister data size. Use the `StableBTreeMap` (memory_id=255) file persistence for large file storage instead of accumulating data in the legacy stable memory region.

6. **Query calls run on a single replica and can be spoofed.** Do not rely on query responses for security-critical decisions. Use update calls or certified variables for trustworthy reads.

### The Canister Template

The template wasm is the canister's runtime: every canister is built by
injecting its Python into it. Unless `BASILISK_TEMPLATE_WASM` names a template
file, a build downloads the template of its own version's release (`v{version}`)
and uses it only if all of this holds:

- `checksums.txt` of that release carries a valid signature,
  `checksums.txt.asc`, by the release key, fingerprint
  `6B7B038DEB77849F1F615E67CA38831314D6AA09`. The public key ships with the
  package (`basilisk/release_key.asc`) and is checked with `gpg` in a fresh
  keyring, so `gpg` must be installed: without it the build stops.
- `checksums.txt` lists this version's sdist (`ic_basilisk-{version}.tar.gz`),
  so another release's signed file cannot be replayed.
- The template's SHA-256 is the one `checksums.txt` lists.

Only a template that passes is moved to
`~/.config/basilisk/{version}/cpython_canister_template.verified.wasm`, where
later builds use it without checking again; it is downloaded to a temporary file
and moved there after verifying. The `cpython_canister_template.wasm` that
v0.17.0 and earlier cached in the same directory, unverified, is not used. Anything else stops the build. There is no fallback to
the `cpython-wasm-3.13.0-ic1` release, which CI publishes from `main` and does
not sign.

If a version's release has no template, the build stops too. Only
`BASILISK_TEMPLATE_FROM_SOURCE=1` (exactly `1`) lets it use an unverified one:
a template built from source, written to
`cpython_canister_template.source-built.wasm` next to the verified one and
never in its place, or one built in a source checkout. A source build's
CPython comes from the unsigned release, so use it for development only.

## Security Checklist for Canister Developers

- [ ] Apply `guard_against_non_controllers` to all admin/sensitive endpoints
- [ ] Reject the anonymous principal (`2vxsx-fae`) in authentication-sensitive endpoints
- [ ] Add a backup controller to your canister (`icp canister update-settings --add-controller`)
- [ ] Monitor cycles balance and set appropriate `freezing_threshold`
- [ ] Do not store secrets (API keys, private keys) in canister state
- [ ] Implement per-caller locking for async operations that mutate financial state
- [ ] Validate and bound user-controlled input sizes
- [ ] Never call `fetchRootKey()` in production frontend code
- [ ] Test guard enforcement with non-controller identities

## Known Limitations

1. **No Python sandbox within the canister.** Python code running inside the canister has full access to all IC APIs, stable memory, and the in-memory filesystem. Access control is enforced at the canister method boundary, not within Python execution.

2. **SSH server has no authentication in dev mode.** The `basilisk sshd` command accepts any connection by default. Only use it on `localhost` or trusted networks.

3. **The release key cannot be revoked.** Each installed version trusts the key it shipped with. If the key is rotated, existing installs keep trusting the old key, and nothing tells them it was replaced. A cached template, and one named with `BASILISK_TEMPLATE_WASM`, are not checked at all.

4. **Canister memory is not encrypted.** On standard application subnets, node operators can inspect canister memory. Use vetKD for on-chain secret management if needed.
