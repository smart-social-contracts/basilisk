# Security Policy

## Reporting Vulnerabilities and Verifying Releases

See [Security](https://github.com/smart-social-contracts#security) on the
organization page: how to report privately, the PGP key, and how to check a
release's signature.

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

3. **`__browse__` reads every stable structure.** When enabled via `__basilisk_features__ = ["browse"]`, the built-in default returns all keys and values in your canister's stable maps, sets, and vectors, so since 0.15.2 and 0.16.0 it is controller-only (`guard_against_non_controllers`); earlier versions served it as a public query. A custom `__browse__` replaces the built-in along with its guard: apply one yourself unless the data is meant to be public.

4. **Cross-canister calls are async and subject to interleaving.** Between `yield` points in async methods, other messages can execute and mutate state (TOCTOU). Implement per-caller locking for financial operations.

5. **`pre_upgrade` can trap if stable memory serialization exceeds instruction limits.** Monitor canister data size. Use the `StableBTreeMap` (memory_id=255) file persistence for large file storage instead of accumulating data in the legacy stable memory region.

6. **Query calls run on a single replica and can be spoofed.** Do not rely on query responses for security-critical decisions. Use update calls or certified variables for trustworthy reads.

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

1. **The subinterpreter sandbox is a fence, not a proof.** Ordinary canister Python has full access to all IC APIs, stable memory and the in-memory filesystem; access control is enforced at the canister method boundary. Third-party code can run instead in the `_basilisk_sandbox` subinterpreter sandbox ([docs/SUBINTERPRETER_AUDIT.md](docs/SUBINTERPRETER_AUDIT.md)): it reaches the host only through the `rpc()` actions the host allows, with plain data, no files, an allow list of audit events, a bytecode budget and a memory cap. It shares the canister's linear memory with the host interpreter, so a memory-safety bug in CPython 3.13.0 itself could cross it. And one C-level call (for example `sum(range(10**13))`) can use up the instruction limit of one message: the message traps and its changes roll back, which the host cannot catch.

2. **SSH server has no authentication in dev mode.** The `basilisk sshd` command accepts any connection by default. Only use it on `localhost` or trusted networks.

3. **Template WASM integrity.** The pre-built WASM template is downloaded from GitHub Releases over HTTPS. No additional checksum verification is currently performed.

4. **Canister memory is not encrypted.** On standard application subnets, node operators can inspect canister memory. Use vetKD for on-chain secret management if needed.
