/*
 * _basilisk_sandbox — Basilisk's subinterpreter sandbox primitive (Phase 2).
 *
 * Runs untrusted/semi-trusted Python code (extensions, rule modules) in an
 * ISOLATED CPython subinterpreter, bound directly to the C-API (no dependency
 * on the provisional stdlib `interpreters`/`_interpreters` module).
 *
 * Public (main-interpreter-only) API:
 *
 *   spawn_subinterpreter(source_code: str, content_hash: str,
 *                        context_id: str = "",
 *                        allowed_actions: Sequence[str] = (),
 *                        rpc_handler: Callable | None = None,
 *                        budget: int = 10_000_000,
 *                        memory_limit: int = 64 MiB) -> int
 *       Verifies sha256(source_code) == content_hash AND that content_hash is
 *       in the approved-hash registry, then creates an isolated
 *       subinterpreter, minimally bootstraps it (sys.path = [], rpc()
 *       builtin injected), and executes source_code in a fresh module
 *       namespace. Returns an opaque handle. Refuses (PermissionError) on
 *       hash mismatch or unapproved hash. Any exception raised by the
 *       sandboxed source tears the interpreter down and re-raises host-side
 *       as RuntimeError carrying only TEXT (plain data — no live objects
 *       cross the boundary).
 *       context_id/allowed_actions come from the capability descriptor
 *       (see basilisk/sandbox.py); rpc_handler is a MAIN-interpreter
 *       callable `(context_id, action, kwargs) -> plain data`.
 *       budget is the per-spawn deterministic bytecode-instruction budget
 *       (counted in the ceval dispatch loop — never wall-clock); when
 *       exhausted the interpreter raises sandbox.BudgetExceeded inside the
 *       sandbox, on every subsequent instruction. budget=0 disables
 *       metering of the code's run (host-only choice); the teardown is
 *       always metered, with a small budget of its own. The main
 *       interpreter is never metered.
 *       memory_limit caps the bytes the sandbox's code holds at once
 *       (CPython's MEM and OBJ allocator domains); past it an allocation
 *       fails with MemoryError. memory_limit=0 lifts the cap (host-only
 *       choice).
 *
 *   close_subinterpreter(handle: int) -> None
 *       Tears down the subinterpreter: its finalizers run metered and
 *       cannot call rpc(); frozen objects are unfrozen first, so the
 *       collector frees them with the rest. Lifecycle is fresh-per-call
 *       by design; there is deliberately NO pooling/reuse.
 *
 *   call_in_subinterpreter(handle: int, function_name: str,
 *                          kwargs: dict | None = None) -> plain data
 *       Call a top-level function defined by the sandboxed source; kwargs
 *       and result are deep-copied plain data (result materialized via the
 *       C API — the sandbox needs no json module).
 *
 *   approve_hash(content_hash: str) / revoke_hash(content_hash: str)
 *       Host-side registry management (main interpreter only, so only
 *       privileged application code can call it).
 *
 * Security invariants (do not weaken without a design review):
 *
 *   1. use_main_obmalloc = 0 — the subinterpreter gets its OWN allocator
 *      state, and per CPython (pylifecycle.c, init_interp_settings) an
 *      own-obmalloc interpreter REQUIRES check_multi_interp_extensions = 1:
 *      flipping this to 1 (shared obmalloc) would both entangle sandbox
 *      allocations with host ones and LIFT the import check. Never flip
 *      it. On this build (--without-pymalloc) there is no arena to drop:
 *      Py_EndInterpreter frees the sandbox's objects as finalization
 *      collects them (teardown_handle unfreezes frozen ones first).
 *   2. check_multi_interp_extensions = 1 — single-phase C extensions are
 *      REFUSED at import inside the sandbox. A sandbox can lift this check
 *      for itself with _imp._override_multi_interp_extensions_check(), so
 *      it is not what keeps the host surface out: every module in the
 *      inittab is multi-phase (see cpython_config.c), and _basilisk_ic is
 *      not in the inittab at all — the host creates it in the main
 *      interpreter's sys.modules only.
 *   3. This module exists in the MAIN interpreter only: its create slot
 *      refuses anywhere else, and each of its functions refuses outside
 *      the main interpreter too. Sandboxed code therefore cannot reach the
 *      spawn primitive to nest interpreters or manage the hash registry.
 *   4. Communication is plain data only. Phase 2 crosses only str (source,
 *      hash), int (handle), and error TEXT. Phase 3's rpc()/result
 *      marshalling must keep it that way.
 *
 * The handle table and registry are C statics: they belong to the HOST
 * (main interpreter). This module must never be initialized in a
 * subinterpreter (invariant 3), so per-interpreter duplication is not a
 * concern.
 */

#include "Python.h"
#include <malloc.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <stdio.h>

/* ------------------------------------------------------------------ */
/* Compact SHA-256 (FIPS 180-4). Local implementation because Basilisk's
 * trimmed CPython has no _hashlib/_sha2 compiled in.                   */
/* ------------------------------------------------------------------ */

typedef struct {
    uint32_t state[8];
    uint64_t bitlen;
    uint8_t buf[64];
    size_t buflen;
} sha256_ctx;

static const uint32_t sha256_k[64] = {
    0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,
    0x923f82a4,0xab1c5ed5,0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,
    0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,0xe49b69c1,0xefbe4786,
    0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,
    0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,
    0x06ca6351,0x14292967,0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,
    0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,0xa2bfe8a1,0xa81a664b,
    0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
    0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,
    0x5b9cca4f,0x682e6ff3,0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,
    0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2
};

#define ROTR(x,n) (((x) >> (n)) | ((x) << (32 - (n))))

static void sha256_transform(sha256_ctx *c, const uint8_t *p) {
    uint32_t w[64], a, b, d, e, f, g, h, s0, s1, t1, t2, ch, maj;
    uint32_t cc;
    int i;
    for (i = 0; i < 16; i++) {
        w[i] = ((uint32_t)p[i*4] << 24) | ((uint32_t)p[i*4+1] << 16) |
               ((uint32_t)p[i*4+2] << 8) | (uint32_t)p[i*4+3];
    }
    for (i = 16; i < 64; i++) {
        s0 = ROTR(w[i-15],7) ^ ROTR(w[i-15],18) ^ (w[i-15] >> 3);
        s1 = ROTR(w[i-2],17) ^ ROTR(w[i-2],19) ^ (w[i-2] >> 10);
        w[i] = w[i-16] + s0 + w[i-7] + s1;
    }
    a = c->state[0]; b = c->state[1]; cc = c->state[2]; d = c->state[3];
    e = c->state[4]; f = c->state[5]; g = c->state[6]; h = c->state[7];
    for (i = 0; i < 64; i++) {
        s1 = ROTR(e,6) ^ ROTR(e,11) ^ ROTR(e,25);
        ch = (e & f) ^ ((~e) & g);
        t1 = h + s1 + ch + sha256_k[i] + w[i];
        s0 = ROTR(a,2) ^ ROTR(a,13) ^ ROTR(a,22);
        maj = (a & b) ^ (a & cc) ^ (b & cc);
        t2 = s0 + maj;
        h = g; g = f; f = e; e = d + t1;
        d = cc; cc = b; b = a; a = t1 + t2;
    }
    c->state[0] += a; c->state[1] += b; c->state[2] += cc; c->state[3] += d;
    c->state[4] += e; c->state[5] += f; c->state[6] += g; c->state[7] += h;
}

static void sha256_init(sha256_ctx *c) {
    c->state[0] = 0x6a09e667; c->state[1] = 0xbb67ae85;
    c->state[2] = 0x3c6ef372; c->state[3] = 0xa54ff53a;
    c->state[4] = 0x510e527f; c->state[5] = 0x9b05688c;
    c->state[6] = 0x1f83d9ab; c->state[7] = 0x5be0cd19;
    c->bitlen = 0;
    c->buflen = 0;
}

static void sha256_update(sha256_ctx *c, const uint8_t *data, size_t len) {
    c->bitlen += (uint64_t)len * 8;
    while (len > 0) {
        size_t take = 64 - c->buflen;
        if (take > len) take = len;
        memcpy(c->buf + c->buflen, data, take);
        c->buflen += take;
        data += take;
        len -= take;
        if (c->buflen == 64) {
            sha256_transform(c, c->buf);
            c->buflen = 0;
        }
    }
}

static void sha256_final_hex(sha256_ctx *c, char out_hex[65]) {
    /* Message bit length is captured BEFORE padding; the padding bytes fed
     * through sha256_update below advance c->bitlen, but that value is no
     * longer read. */
    uint64_t bitlen = c->bitlen;
    uint8_t pad[64 + 8] = {0x80}; /* 0x80 then zeros */
    size_t padlen = (c->buflen < 56) ? (56 - c->buflen) : (120 - c->buflen);
    uint8_t lenbuf[8];
    int i;

    for (i = 0; i < 8; i++) {
        lenbuf[i] = (uint8_t)(bitlen >> (56 - 8 * i));
    }
    sha256_update(c, pad, padlen);
    sha256_update(c, lenbuf, 8);
    /* buflen is now 0: (buflen + padlen) % 64 == 56, plus 8 == 64. */

    for (i = 0; i < 8; i++) {
        static const char hexd[] = "0123456789abcdef";
        uint32_t v = c->state[i];
        out_hex[i*8]     = hexd[(v >> 28) & 0xf];
        out_hex[i*8 + 1] = hexd[(v >> 24) & 0xf];
        out_hex[i*8 + 2] = hexd[(v >> 20) & 0xf];
        out_hex[i*8 + 3] = hexd[(v >> 16) & 0xf];
        out_hex[i*8 + 4] = hexd[(v >> 12) & 0xf];
        out_hex[i*8 + 5] = hexd[(v >> 8) & 0xf];
        out_hex[i*8 + 6] = hexd[(v >> 4) & 0xf];
        out_hex[i*8 + 7] = hexd[v & 0xf];
    }
    out_hex[64] = '\0';
}

static void sha256_hex(const uint8_t *data, size_t len, char out_hex[65]) {
    sha256_ctx c;
    sha256_init(&c);
    sha256_update(&c, data, len);
    sha256_final_hex(&c, out_hex);
}

/* ------------------------------------------------------------------ */
/* Plain-data marshaller                                               */
/*                                                                     */
/* THE single enforcement point of the plain-data boundary (Phase 3).  */
/* Objects crossing between interpreters are ENCODED into a C byte     */
/* buffer with the source interpreter active, then DECODED into brand- */
/* new objects with the target interpreter active. No PyObject pointer */
/* ever crosses; the buffer lives in raw malloc memory (interpreter-   */
/* independent — obmalloc arenas are per-interpreter and must not be   */
/* used for data that outlives a swap).                                */
/*                                                                     */
/* Accepted types (JSON-equivalent): None, bool, int (64-bit), float,  */
/* str, list/tuple (both decode as list), dict with str keys — the     */
/* exact built-in types only. A subclass would run Python code of the  */
/* interpreter that owns it (__len__, __getitem__, __index__, ...)     */
/* while it is being encoded, and so would the codec error handler for */
/* a str that holds a lone surrogate, which is refused first. So no    */
/* Python code runs in the encoder, and a container cannot change      */
/* while it is read.                                                   */
/* Everything else is rejected with the TYPE NAME only — never repr(), */
/* which could leak host data into the sandbox.                        */
/* ------------------------------------------------------------------ */

/* --- Instruction metering (provided by the ic-metering libpython patch,
 * see patches/0007-instruction-metering.patch). Deterministic bytecode
 * budget checked in the ceval DISPATCH() loop; never wall-clock. The main
 * interpreter is never enabled (budget stays 0 there). */
extern void _PyBasilisk_MeterEnable(PyThreadState *tstate, uint64_t budget,
                                    PyObject *exc_type);
extern uint64_t _PyBasilisk_MeterUsed(PyThreadState *tstate);

/* CPython's own gc.unfreeze(), for one interpreter. */
extern void _PyGC_Unfreeze(PyInterpreterState *interp);

/* Default per-spawn budget: 10M bytecode instructions, far above any
 * legitimate extension/rule evaluation. It counts bytecode only: one call
 * into a C builtin is a few instructions however long it runs, so it does
 * not bound the canister instructions a sandbox spends. The memory cap
 * bounds what such a call allocates, and the canister's per-message
 * instruction limit is the last bound (the message traps and rolls back).
 * Explicit budget=0 disables metering (host's choice, e.g. for trusted
 * rule modules — sandboxed code cannot influence it). */
#define SANDBOX_DEFAULT_BUDGET 10000000ULL

/* Budget of a sandbox's teardown, whatever its own budget was (0
 * included): the finalizers, atexit and weakref callbacks that
 * Py_EndInterpreter runs are sandboxed code too. A teardown that runs no
 * sandbox hooks uses next to none of it. */
#define SANDBOX_TEARDOWN_BUDGET 100000ULL

/* Default cap on the memory a sandbox's code holds at once. */
#define SANDBOX_DEFAULT_MEMORY (64ULL * 1024 * 1024)

/* What a sandbox's teardown may allocate on top of what it holds then:
 * CPython's own finalization allocates a little; a finalizer that tries
 * more gets MemoryError. */
#define SANDBOX_TEARDOWN_MEMORY ((size_t)8 * 1024 * 1024)

#define PD_MAX_DEPTH 32
#define PD_MAX_BYTES (4u * 1024u * 1024u)

typedef struct {
    uint8_t *buf;
    size_t len;
    size_t cap;
} pd_buf;

static int pd_write(pd_buf *b, const void *data, size_t n) {
    if (b->len + n > PD_MAX_BYTES) {
        return -1;
    }
    if (b->len + n > b->cap) {
        size_t cap = b->cap ? b->cap * 2 : 256;
        while (cap < b->len + n) cap *= 2;
        uint8_t *nb = realloc(b->buf, cap);
        if (nb == NULL) return -1;
        b->buf = nb;
        b->cap = cap;
    }
    memcpy(b->buf + b->len, data, n);
    b->len += n;
    return 0;
}

static int pd_write_u32(pd_buf *b, uint32_t v) {
    return pd_write(b, &v, 4);
}

/* A container is written as its tag and a 32-bit count. The count is
 * filled in after the items, from the number actually written, so the
 * header always matches what follows it. */
static int pd_begin_container(pd_buf *b, const char *tag, size_t *count_at) {
    if (pd_write(b, tag, 1) != 0) {
        return -1;
    }
    *count_at = b->len;
    return pd_write_u32(b, 0);
}

static void pd_end_container(pd_buf *b, size_t count_at, uint32_t count) {
    memcpy(b->buf + count_at, &count, 4);
}

static int pd_encode(PyObject *obj, pd_buf *b, char *err, size_t errlen,
                     int depth);

/* Whether a str holds a lone surrogate. Such a str cannot be encoded as
 * UTF-8, and the encoder would look up the "strict" error handler in the
 * active interpreter's codec registry, where sandboxed code can register
 * a function of its own under that name. */
static int pd_has_surrogate(PyObject *s) {
    int kind = PyUnicode_KIND(s);
    if (kind == PyUnicode_1BYTE_KIND) {
        return 0; /* Latin-1: no surrogates */
    }
    const void *data = PyUnicode_DATA(s);
    Py_ssize_t n = PyUnicode_GET_LENGTH(s);
    for (Py_ssize_t i = 0; i < n; i++) {
        if (Py_UNICODE_IS_SURROGATE(PyUnicode_READ(kind, data, i))) {
            return 1;
        }
    }
    return 0;
}

static int pd_encode_nomem(char *err, size_t errlen) {
    snprintf(err, errlen, "plain-data buffer limit exceeded (%u bytes)",
             PD_MAX_BYTES);
    return -1;
}

/* An exact list or tuple. Each item is held by a strong reference while
 * it is encoded. */
static int pd_encode_items(PyObject *seq, pd_buf *b, char *err,
                           size_t errlen, int depth) {
    size_t count_at;
    uint32_t count = 0;
    if (pd_begin_container(b, "L", &count_at) != 0) {
        return pd_encode_nomem(err, errlen);
    }
    for (Py_ssize_t i = 0; i < PySequence_Fast_GET_SIZE(seq); i++) {
        PyObject *item = Py_NewRef(PySequence_Fast_GET_ITEM(seq, i));
        int rc = pd_encode(item, b, err, errlen, depth + 1);
        Py_DECREF(item);
        if (rc != 0) {
            return -1;
        }
        count++;
    }
    pd_end_container(b, count_at, count);
    return 0;
}

/* An exact dict with exact str keys. Key and value are held by strong
 * references while they are encoded. */
static int pd_encode_dict(PyObject *dict, pd_buf *b, char *err,
                          size_t errlen, int depth) {
    size_t count_at;
    uint32_t count = 0;
    if (pd_begin_container(b, "M", &count_at) != 0) {
        return pd_encode_nomem(err, errlen);
    }
    PyObject *key, *value;
    Py_ssize_t pos = 0;
    while (PyDict_Next(dict, &pos, &key, &value)) {
        if (!PyUnicode_CheckExact(key)) {
            snprintf(err, errlen,
                     "dict keys must be str at the plain-data boundary "
                     "(got %.100s)", Py_TYPE(key)->tp_name);
            return -1;
        }
        Py_INCREF(key);
        Py_INCREF(value);
        int rc = pd_encode(key, b, err, errlen, depth + 1);
        if (rc == 0) {
            rc = pd_encode(value, b, err, errlen, depth + 1);
        }
        Py_DECREF(key);
        Py_DECREF(value);
        if (rc != 0) {
            return -1;
        }
        count++;
    }
    pd_end_container(b, count_at, count);
    return 0;
}

/* Encode obj into b. Returns 0 on success; on failure returns -1 with a
 * sanitized message in err (no repr of the value). Must run with the
 * interpreter OWNING obj active. Runs no Python code and never leaves a
 * Python exception set. */
static int pd_encode(PyObject *obj, pd_buf *b, char *err, size_t errlen,
                     int depth) {
    if (depth > PD_MAX_DEPTH) {
        snprintf(err, errlen, "nesting depth exceeds %d", PD_MAX_DEPTH);
        return -1;
    }
    if (obj == Py_None) {
        return pd_write(b, "N", 1) == 0 ? 0 : pd_encode_nomem(err, errlen);
    }
    if (PyBool_Check(obj)) { /* before PyLong: bool subclasses int */
        if (pd_write(b, obj == Py_True ? "T" : "F", 1) != 0) goto nomem;
        return 0;
    }
    if (PyLong_CheckExact(obj)) {
        int overflow = 0;
        long long v = PyLong_AsLongLongAndOverflow(obj, &overflow);
        if (overflow != 0 || (v == -1 && PyErr_Occurred())) {
            PyErr_Clear();
            snprintf(err, errlen,
                     "int does not fit in 64 bits (plain-data boundary)");
            return -1;
        }
        if (pd_write(b, "I", 1) != 0 || pd_write(b, &v, 8) != 0) goto nomem;
        return 0;
    }
    if (PyFloat_CheckExact(obj)) {
        double d = PyFloat_AS_DOUBLE(obj);
        if (pd_write(b, "D", 1) != 0 || pd_write(b, &d, 8) != 0) goto nomem;
        return 0;
    }
    if (PyUnicode_CheckExact(obj)) {
        Py_ssize_t n = 0;
        const char *s = pd_has_surrogate(obj)
                            ? NULL : PyUnicode_AsUTF8AndSize(obj, &n);
        if (s == NULL) {
            PyErr_Clear();
            snprintf(err, errlen, "string is not encodable as UTF-8");
            return -1;
        }
        if (pd_write(b, "S", 1) != 0 || pd_write_u32(b, (uint32_t)n) != 0 ||
            pd_write(b, s, (size_t)n) != 0) goto nomem;
        return 0;
    }
    if (PyList_CheckExact(obj) || PyTuple_CheckExact(obj)) {
        return pd_encode_items(obj, b, err, errlen, depth);
    }
    if (PyDict_CheckExact(obj)) {
        return pd_encode_dict(obj, b, err, errlen, depth);
    }
    /* Type name only — never the value. */
    snprintf(err, errlen,
             "type %.100s cannot cross the plain-data boundary "
             "(allowed: None, bool, int, float, str, list, dict; "
             "not their subclasses)",
             Py_TYPE(obj)->tp_name);
    return -1;

nomem:
    return pd_encode_nomem(err, errlen);
}

/* Decode one value from *p (advancing it) into a NEW object owned by the
 * CURRENTLY ACTIVE interpreter. Returns NULL with a Python exception set
 * on malformed input (which would indicate a bug, not user error). The
 * decoder keeps its own depth limit and reads no count larger than the
 * bytes left could hold, whatever the encoder wrote. */
static PyObject *pd_decode(const uint8_t **p, const uint8_t *end,
                           int depth) {
    if (depth > PD_MAX_DEPTH) goto corrupt;
    if (*p >= end) goto corrupt;
    uint8_t tag = *(*p)++;
    switch (tag) {
    case 'N':
        Py_RETURN_NONE;
    case 'T':
        Py_RETURN_TRUE;
    case 'F':
        Py_RETURN_FALSE;
    case 'I': {
        long long v;
        if (end - *p < 8) goto corrupt;
        memcpy(&v, *p, 8);
        *p += 8;
        return PyLong_FromLongLong(v);
    }
    case 'D': {
        double d;
        if (end - *p < 8) goto corrupt;
        memcpy(&d, *p, 8);
        *p += 8;
        return PyFloat_FromDouble(d);
    }
    case 'S': {
        uint32_t n;
        if (end - *p < 4) goto corrupt;
        memcpy(&n, *p, 4);
        *p += 4;
        if ((size_t)(end - *p) < n) goto corrupt;
        PyObject *s = PyUnicode_FromStringAndSize((const char *)*p,
                                                  (Py_ssize_t)n);
        *p += n;
        return s;
    }
    case 'L': {
        uint32_t n;
        if (end - *p < 4) goto corrupt;
        memcpy(&n, *p, 4);
        *p += 4;
        if ((size_t)(end - *p) < n) goto corrupt; /* >= 1 byte per item */
        PyObject *list = PyList_New((Py_ssize_t)n);
        if (list == NULL) return NULL;
        for (uint32_t i = 0; i < n; i++) {
            PyObject *item = pd_decode(p, end, depth + 1);
            if (item == NULL) {
                Py_DECREF(list);
                return NULL;
            }
            PyList_SET_ITEM(list, (Py_ssize_t)i, item);
        }
        return list;
    }
    case 'M': {
        uint32_t n;
        if (end - *p < 4) goto corrupt;
        memcpy(&n, *p, 4);
        *p += 4;
        if ((size_t)(end - *p) / 2 < n) goto corrupt; /* >= 2 bytes each */
        PyObject *dict = PyDict_New();
        if (dict == NULL) return NULL;
        for (uint32_t i = 0; i < n; i++) {
            PyObject *key = pd_decode(p, end, depth + 1);
            PyObject *value = key ? pd_decode(p, end, depth + 1) : NULL;
            if (key == NULL || value == NULL) {
                Py_XDECREF(key);
                Py_XDECREF(value);
                Py_DECREF(dict);
                return NULL;
            }
            int rc = PyDict_SetItem(dict, key, value);
            Py_DECREF(key);
            Py_DECREF(value);
            if (rc != 0) {
                Py_DECREF(dict);
                return NULL;
            }
        }
        return dict;
    }
    default:
        break;
    }
corrupt:
    PyErr_SetString(PyExc_RuntimeError,
                    "corrupt plain-data buffer (internal error)");
    return NULL;
}

/* ------------------------------------------------------------------ */
/* Memory cap                                                          */
/*                                                                     */
/* The MEM and OBJ allocator domains and the arena allocator (which    */
/* gives the thread's frame stack its chunks) are wrapped once, at the */
/* first spawn. While a sandbox is active, each block allocated is     */
/* charged to it (by its usable size, or by the arena size given) and  */
/* released when freed; past the cap an allocation fails and CPython   */
/* raises MemoryError. Which sandbox is active is known exactly,       */
/* because every thread-state swap goes through activate_sandbox() /   */
/* activate_main() below. The wrapped allocators are in place only     */
/* while a sandbox is active: the main interpreter runs on CPython's   */
/* own, exactly as before. Both allocate from the same malloc, so a    */
/* block may be freed under either.                                    */
/*                                                                     */
/* What a sandbox's code can make CPython allocate goes through these  */
/* three. PyMem_RawMalloc() and malloc() serve fixed-size interpreter  */
/* and thread-state structures, path and locale conversions behind     */
/* posix and open() (refused in a sandbox), and a compiler temporary   */
/* in proportion to the code compiled (a constant factor on charged    */
/* objects). This module's own plain-data buffers use malloc too; they */
/* are bounded by PD_MAX_BYTES and freed at the end of each call.      */
/* ------------------------------------------------------------------ */

typedef struct {
    size_t used;  /* bytes of the blocks the sandbox holds */
    size_t limit; /* SIZE_MAX: not capped (creation, or memory_limit=0) */
    int refused;  /* the cap refused an allocation in the current run */
} sandbox_memory;

static sandbox_memory *active_memory = NULL; /* NULL: main is active */
static PyMemAllocatorEx base_mem_allocator, base_obj_allocator;
static PyObjectArenaAllocator base_arena_allocator;
static PyMemAllocatorEx capped_mem_allocator, capped_obj_allocator;
static PyObjectArenaAllocator capped_arena_allocator;
static int memory_cap_ready = 0;

static int memory_fits(sandbox_memory *m, size_t size) {
    if (size <= m->limit && m->used <= m->limit - size) {
        return 1;
    }
    m->refused = 1;
    return 0;
}

static void memory_charge(sandbox_memory *m, void *block) {
    if (block != NULL) {
        m->used += malloc_usable_size(block);
    }
}

/* The count never goes below zero: a block the sandbox did not allocate
 * (none should reach it) releases nothing it was not charged. */
static void memory_release(sandbox_memory *m, void *block) {
    if (block != NULL) {
        size_t n = malloc_usable_size(block);
        m->used = n < m->used ? m->used - n : 0;
    }
}

static void *capped_malloc(void *ctx, size_t size) {
    PyMemAllocatorEx *base = ctx;
    sandbox_memory *m = active_memory;
    if (m == NULL) {
        return base->malloc(base->ctx, size);
    }
    if (!memory_fits(m, size)) {
        return NULL;
    }
    void *block = base->malloc(base->ctx, size);
    memory_charge(m, block);
    return block;
}

static void *capped_calloc(void *ctx, size_t nelem, size_t elsize) {
    PyMemAllocatorEx *base = ctx;
    sandbox_memory *m = active_memory;
    if (m == NULL) {
        return base->calloc(base->ctx, nelem, elsize);
    }
    if (elsize != 0 && nelem > SIZE_MAX / elsize) {
        return NULL;
    }
    if (!memory_fits(m, nelem * elsize)) {
        return NULL;
    }
    void *block = base->calloc(base->ctx, nelem, elsize);
    memory_charge(m, block);
    return block;
}

static void *capped_realloc(void *ctx, void *ptr, size_t size) {
    PyMemAllocatorEx *base = ctx;
    sandbox_memory *m = active_memory;
    if (m == NULL) {
        return base->realloc(base->ctx, ptr, size);
    }
    size_t old = ptr != NULL ? malloc_usable_size(ptr) : 0;
    sandbox_memory others = {old < m->used ? m->used - old : 0, m->limit, 0};
    if (!memory_fits(&others, size)) {
        m->refused = 1;
        return NULL;
    }
    void *block = base->realloc(base->ctx, ptr, size);
    if (block != NULL) {
        m->used = others.used;
        memory_charge(m, block);
    }
    return block;
}

static void capped_free(void *ctx, void *ptr) {
    PyMemAllocatorEx *base = ctx;
    if (active_memory != NULL) {
        memory_release(active_memory, ptr);
    }
    base->free(base->ctx, ptr);
}

/* Arena blocks (on the host they come from mmap) are charged by the size
 * CPython passes, which it passes again when it frees them. */
static void *capped_arena_alloc(void *ctx, size_t size) {
    sandbox_memory *m = active_memory;
    if (m != NULL && !memory_fits(m, size)) {
        return NULL;
    }
    void *block = base_arena_allocator.alloc(base_arena_allocator.ctx, size);
    if (block != NULL && m != NULL) {
        m->used += size;
    }
    return block;
}

static void capped_arena_free(void *ctx, void *ptr, size_t size) {
    sandbox_memory *m = active_memory;
    if (m != NULL && ptr != NULL) {
        m->used = size < m->used ? m->used - size : 0;
    }
    base_arena_allocator.free(base_arena_allocator.ctx, ptr, size);
}

/* The cap charges a block by malloc_usable_size(), so both domains must
 * allocate with malloc itself, as CPython built --without-pymalloc does
 * (the canister's build); spawn refuses otherwise. */
static int ensure_memory_cap(void) {
    if (memory_cap_ready) {
        return 0;
    }
    PyMemAllocatorEx raw;
    PyMem_GetAllocator(PYMEM_DOMAIN_RAW, &raw);
    PyMem_GetAllocator(PYMEM_DOMAIN_MEM, &base_mem_allocator);
    PyMem_GetAllocator(PYMEM_DOMAIN_OBJ, &base_obj_allocator);
    if (base_mem_allocator.malloc != raw.malloc ||
        base_obj_allocator.malloc != raw.malloc) {
        PyErr_SetString(PyExc_RuntimeError,
                        "refusing to spawn: the sandbox memory cap needs "
                        "CPython's allocators on malloc (a build "
                        "--without-pymalloc)");
        return -1;
    }
    PyObject_GetArenaAllocator(&base_arena_allocator);
    capped_mem_allocator = (PyMemAllocatorEx){
        &base_mem_allocator, capped_malloc, capped_calloc, capped_realloc,
        capped_free};
    capped_obj_allocator = (PyMemAllocatorEx){
        &base_obj_allocator, capped_malloc, capped_calloc, capped_realloc,
        capped_free};
    capped_arena_allocator = (PyObjectArenaAllocator){
        NULL, capped_arena_alloc, capped_arena_free};
    memory_cap_ready = 1;
    return 0;
}

/* Charge what follows to m (a sandbox's), or to nobody (NULL: main). The
 * wrapped allocators are installed when a sandbox becomes active and
 * CPython's own are put back when the main interpreter does. */
static void use_memory_of(sandbox_memory *m) {
    if (m != NULL && active_memory == NULL) {
        PyMem_SetAllocator(PYMEM_DOMAIN_MEM, &capped_mem_allocator);
        PyMem_SetAllocator(PYMEM_DOMAIN_OBJ, &capped_obj_allocator);
        PyObject_SetArenaAllocator(&capped_arena_allocator);
    }
    else if (m == NULL && active_memory != NULL) {
        PyMem_SetAllocator(PYMEM_DOMAIN_MEM, &base_mem_allocator);
        PyMem_SetAllocator(PYMEM_DOMAIN_OBJ, &base_obj_allocator);
        PyObject_SetArenaAllocator(&base_arena_allocator);
    }
    active_memory = m;
}

/* ------------------------------------------------------------------ */
/* Handle table                                                        */
/* ------------------------------------------------------------------ */

/* Fresh-per-call lifecycle on a single-threaded canister: realistically one
 * live sandbox at a time, but allow a few for host code that prepares
 * several before closing them. Fails loudly when exhausted. */
#define SANDBOX_MAX_HANDLES 8

#define SANDBOX_MAX_ACTIONS 32
#define SANDBOX_MAX_ACTION_LEN 64
#define SANDBOX_MAX_CONTEXT_ID 128

typedef struct {
    int in_use;
    PyThreadState *tstate;   /* the subinterpreter's thread state */
    PyObject *globals;       /* module namespace dict (owned BY the sub-
                                interpreter's allocator; only touched with
                                the subinterpreter active) */

    /* --- capability data (host-side, plain C — no PyObject shared) --- */
    char context_id[SANDBOX_MAX_CONTEXT_ID];
    char allowed_actions[SANDBOX_MAX_ACTIONS][SANDBOX_MAX_ACTION_LEN];
    int n_allowed_actions;

    /* Main-interpreter callable handling rpc(action, **kwargs). Owned by
     * the MAIN interpreter: only touched (incl. decref) with main active. */
    PyObject *rpc_handler;

    /* The main interpreter's thread state at spawn time, so the rpc()
     * builtin (running with the SUBinterpreter active) can swap over. */
    PyThreadState *main_tstate;

    int in_rpc; /* re-entrancy guard */
    int closing; /* set for the teardown: rpc() refuses from then on */
    uint64_t budget; /* the spawn's budget; 0 = unmetered */
    sandbox_memory memory; /* what its code holds, and its cap */
} sandbox_handle;

static sandbox_handle sandbox_handles[SANDBOX_MAX_HANDLES];

/* Every thread-state swap of this module, so the memory cap always knows
 * whose allocations follow. */
static void activate_sandbox(sandbox_handle *h) {
    PyThreadState_Swap(h->tstate);
    use_memory_of(&h->memory);
}

static void activate_main(PyThreadState *main_ts) {
    PyThreadState_Swap(main_ts);
    use_memory_of(NULL);
}

static int action_is_allowed(const sandbox_handle *h, const char *action) {
    for (int i = 0; i < h->n_allowed_actions; i++) {
        if (strncmp(h->allowed_actions[i], action,
                    SANDBOX_MAX_ACTION_LEN) == 0) {
            return 1;
        }
    }
    return 0;
}

/* Approved-hash registry: array of 64-char lowercase hex strings. Kept as
 * plain C data (not a Python set) so no PyObject is shared host-side. */
#define SANDBOX_MAX_HASHES 64
static char approved_hashes[SANDBOX_MAX_HASHES][65];
static int n_approved_hashes = 0;

static int hash_is_approved(const char *hex) {
    for (int i = 0; i < n_approved_hashes; i++) {
        if (strcmp(approved_hashes[i], hex) == 0) {
            return 1;
        }
    }
    return 0;
}

/* Validate + lowercase a 64-hex-char string. Returns 0 on success. */
static int normalize_hash(const char *in, char out[65]) {
    if (strlen(in) != 64) {
        return -1;
    }
    for (int i = 0; i < 64; i++) {
        char ch = in[i];
        if (ch >= 'A' && ch <= 'F') ch = (char)(ch - 'A' + 'a');
        if (!((ch >= '0' && ch <= '9') || (ch >= 'a' && ch <= 'f'))) {
            return -1;
        }
        out[i] = ch;
    }
    out[64] = '\0';
    return 0;
}

/* ------------------------------------------------------------------ */
/* Audit hook                                                          */
/*                                                                     */
/* One C audit hook, added at the first spawn, so it is in place before */
/* any sandbox exists. CPython calls it for every audit event of every */
/* interpreter; it acts only outside the main interpreter, where it    */
/* lets through the events on an allow list and refuses all others. A  */
/* sandbox cannot remove a C hook.                                     */
/*                                                                     */
/* What this does not prove: the sandbox is a CPython subinterpreter   */
/* in the host's own memory. The hook keeps sandboxed code to what     */
/* CPython checks (no hand-made code objects, no unchecked unmarshal,  */
/* no reach into other interpreters through the audited functions),    */
/* but a bug in CPython itself can still cross that fence.             */
/* ------------------------------------------------------------------ */

/* Set while spawn is inside Py_NewInterpreterFromConfig. Only CPython's
 * own initialization of the new interpreter runs then, never sandboxed
 * code, and it opens the standard streams on file descriptors 0-2 (which
 * the bootstrap drops again). */
static int sandbox_creating = 0;

/* Set by the hook itself when it sees the probe event, so spawn knows the
 * hook is active, not just that adding it returned. */
static int audit_hook_active = 0;
static const char AUDIT_PROBE[] = "_basilisk_sandbox.audit_hook_probe";

/* The audit events a sandbox may raise: those of the import system, the
 * compiler and plain Python, which a realm's loader and legislation
 * library need. Every other event is refused, "open" among them (files
 * and descriptors are the host's), and so is any event a later CPython
 * adds, until it is looked at. Two entries are narrowed in
 * sandbox_event_allowed. */
static const char *const sandbox_allowed_events[] = {
    "import",                   /* importing a module */
    "compile",                  /* compile(), exec() of text, ast.parse() */
    "exec",                     /* running compiled or frozen code */
    "object.__getattr__",       /* reading __code__, tb_frame, f_code, ... */
    "object.__setattr__",       /* a type's __name__, __bases__, ...;
                                   never a function's __code__ */
    "object.__delattr__",
    "builtins.id",
    "sys._getframe",
    "sys._getframemodulename",
    "sys.unraisablehook",       /* calling the sandbox's own hook */
    "cpython.PyInterpreterState_Clear", /* its own teardown */
    "marshal.loads",            /* frozen modules only */
    NULL
};

extern const struct _frozen *_PyImport_FrozenBootstrap;
extern const struct _frozen *_PyImport_FrozenStdlib;
extern const struct _frozen *_PyImport_FrozenTest;

/* Whether data is exactly the code of a module frozen into the
 * interpreter image. Every frozen import unmarshals such code (made by the
 * compiler when the image was built); other bytes could make a code
 * object the compiler never checked. */
static int is_frozen_code(PyObject *data) {
    const struct _frozen *const tables[] = {
        _PyImport_FrozenBootstrap, _PyImport_FrozenStdlib,
        _PyImport_FrozenTest, PyImport_FrozenModules};
    if (!PyBytes_Check(data)) {
        return 0;
    }
    Py_ssize_t size = PyBytes_GET_SIZE(data);
    for (size_t t = 0; t < sizeof(tables) / sizeof(tables[0]); t++) {
        for (const struct _frozen *p = tables[t];
             p != NULL && p->name != NULL; p++) {
            if (p->code != NULL && (Py_ssize_t)p->size == size &&
                memcmp(p->code, PyBytes_AS_STRING(data), (size_t)size) == 0) {
                return 1;
            }
        }
    }
    return 0;
}

/* The arguments are CPython's for its own events, but sandboxed code can
 * raise any event with any arguments through sys.audit(), so their shape
 * is checked before they are read. */
static int sandbox_event_allowed(const char *event, PyObject *args) {
    int listed = 0;
    for (int i = 0; sandbox_allowed_events[i] != NULL && !listed; i++) {
        listed = strcmp(event, sandbox_allowed_events[i]) == 0;
    }
    if (!listed || !PyTuple_Check(args)) {
        return 0;
    }
    if (strcmp(event, "marshal.loads") == 0) {
        return PyTuple_GET_SIZE(args) == 1 &&
               is_frozen_code(PyTuple_GET_ITEM(args, 0));
    }
    if (strcmp(event, "object.__setattr__") == 0) {
        /* A function's code is what it was compiled with. */
        PyObject *name = PyTuple_GET_SIZE(args) == 3
                             ? PyTuple_GET_ITEM(args, 1) : NULL;
        return name != NULL && PyUnicode_Check(name) &&
               !PyUnicode_EqualToUTF8(name, "__code__");
    }
    return 1;
}

static int sandbox_audit_hook(const char *event, PyObject *args,
                              void *data) {
    if (strcmp(event, AUDIT_PROBE) == 0) {
        audit_hook_active = 1;
        return 0;
    }
    PyThreadState *ts = PyThreadState_GetUnchecked();
    if (ts == NULL || sandbox_creating ||
        PyThreadState_GetInterpreter(ts) == PyInterpreterState_Main()) {
        return 0;
    }
    if (sandbox_event_allowed(event, args)) {
        return 0;
    }
    PyErr_Format(PyExc_PermissionError, "%s is not available in a sandbox",
                 event);
    return -1;
}

static int ensure_audit_hook(void) {
    if (audit_hook_active) {
        return 0;
    }
    if (PySys_AddAuditHook(sandbox_audit_hook, NULL) < 0 ||
        PySys_Audit(AUDIT_PROBE, NULL) < 0) {
        return -1;
    }
    if (!audit_hook_active) {
        PyErr_SetString(PyExc_RuntimeError,
                        "refusing to spawn: the sandbox audit hook could "
                        "not be installed");
        return -1;
    }
    return 0;
}

/* ------------------------------------------------------------------ */
/* Spawn / close                                                       */
/* ------------------------------------------------------------------ */

/* The audit-mandated sandbox configuration. See file header for why
 * use_main_obmalloc / check_multi_interp_extensions must never change. */
static PyInterpreterConfig sandbox_interp_config(void) {
    PyInterpreterConfig config = {
        .use_main_obmalloc = 0,
        .allow_fork = 0,
        .allow_exec = 0,
        .allow_threads = 0,
        .allow_daemon_threads = 0,
        .check_multi_interp_extensions = 1,
        .gil = PyInterpreterConfig_OWN_GIL,
    };
    return config;
}

/* Release an exception that crosses as text only, with its traceback and
 * the exceptions chained to it dropped first. Out of memory, CPython raises
 * a static MemoryError that is never freed; its traceback would otherwise
 * keep the sandbox's last frames alive after the call. */
static void release_exception(PyObject *exc) {
    for (int i = 0; exc != NULL && i < 64; i++) {
        PyObject *context = PyException_GetContext(exc);
        PyException_SetTraceback(exc, Py_None);
        PyException_SetContext(exc, NULL);
        PyException_SetCause(exc, NULL);
        Py_DECREF(exc);
        exc = context;
    }
    Py_XDECREF(exc);
}

/* Capture the current (sub)interpreter's pending exception as text into
 * buf. Must be called with the failing interpreter active. Clears the
 * error. In a sandbox this runs sandboxed code: the exception's __str__,
 * a metaclass's __name__, and the codec error handler for a text that
 * holds a lone surrogate. It runs with the sandbox active and its meter
 * on, as all sandboxed code does; only the text it yields crosses. */
static void capture_error_text(char *buf, size_t buflen) {
    PyObject *exc = PyErr_GetRaisedException();
    buf[0] = '\0';
    if (exc == NULL) {
        snprintf(buf, buflen, "unknown error (no exception set)");
        return;
    }
    {
        PyObject *s = PyObject_Str(exc);
        const char *msg = s ? PyUnicode_AsUTF8(s) : NULL;
        if (msg == NULL) {
            PyErr_Clear();
        }
        PyObject *tname = PyObject_GetAttrString((PyObject *)Py_TYPE(exc),
                                                 "__name__");
        const char *name = tname ? PyUnicode_AsUTF8(tname) : NULL;
        if (name == NULL) {
            PyErr_Clear();
        }
        snprintf(buf, buflen, "%s: %s",
                 name ? name : "Exception",
                 msg ? msg : "<unprintable>");
        Py_XDECREF(s);
        Py_XDECREF(tname);
    }
    release_exception(exc);
    PyErr_Clear();
}

/* Tear down the subinterpreter in `handle` and swap back to `main_ts`.
 * Safe to call with either the subinterpreter or main active. */
static void teardown_handle(sandbox_handle *h, PyThreadState *main_ts) {
    if (PyThreadState_Get() != h->tstate) {
        PyThreadState_Swap(h->tstate);
    }
    use_memory_of(&h->memory);
    /* Finalization runs sandboxed code (__del__, atexit and weakref
     * callbacks). It cannot call the host, and the meter stays on until
     * the interpreter is gone, with a budget of its own. The meter's
     * exception type belongs to this interpreter and is released here, so
     * a trip during teardown raises RuntimeError. */
    h->closing = 1;
    _PyBasilisk_MeterEnable(h->tstate, SANDBOX_TEARDOWN_BUDGET, NULL);
    /* Frozen objects go back to the collector, so that finalization frees
     * them with the rest. */
    _PyGC_Unfreeze(PyThreadState_GetInterpreter(h->tstate));
    /* The cap holds through the teardown, widened by what CPython's own
     * finalization needs. */
    if (h->memory.limit != SIZE_MAX) {
        size_t held = h->memory.used > h->memory.limit ? h->memory.used
                                                       : h->memory.limit;
        h->memory.limit = held < SIZE_MAX - SANDBOX_TEARDOWN_MEMORY
                              ? held + SANDBOX_TEARDOWN_MEMORY : SIZE_MAX;
    }
    Py_XDECREF(h->globals);
    h->globals = NULL;
    Py_EndInterpreter(h->tstate);
    /* Py_EndInterpreter leaves no current thread state. */
    activate_main(main_ts);
    /* The rpc handler is a MAIN-interpreter object: release it with main
     * active (we just swapped). */
    Py_XDECREF(h->rpc_handler);
    h->rpc_handler = NULL;
    h->main_tstate = NULL;
    h->n_allowed_actions = 0;
    h->context_id[0] = '\0';
    h->in_rpc = 0;
    h->closing = 0;
    h->budget = 0;
    h->tstate = NULL;
    h->in_use = 0;
}

/* A sandbox whose budget is gone is reported as such, whatever text its
 * exception gave: the host recognises a spent sandbox by this text, and
 * once the budget is gone the exception's own __str__ cannot run. */
static void report_spent_budget(const sandbox_handle *h, char *text,
                                size_t len) {
    if (h->budget == 0 || _PyBasilisk_MeterUsed(h->tstate) <= h->budget) {
        return;
    }
    char spent[64];
    snprintf(spent, sizeof(spent), "instruction budget (%llu) exhausted",
             (unsigned long long)h->budget);
    if (strstr(text, spent) == NULL) {
        snprintf(text, len, "BudgetExceeded: %s", spent);
    }
}

/* A run that failed after the cap refused an allocation says so: on that
 * path CPython 3.13.0 can lose the MemoryError itself while it unwinds
 * deep frames (frame.c take_ownership clears it), and the text would
 * otherwise be a bare SystemError. */
static void report_memory_cap(const sandbox_handle *h, char *text,
                              size_t len) {
    size_t n = strlen(text);
    if (h->memory.refused && n < len) {
        snprintf(text + n, len - n, " (memory cap of %zu bytes reached)",
                 h->memory.limit);
    }
}

/* --------------------------------------------------------------- */
/* rpc() builtin — injected into each sandbox at spawn time          */
/* --------------------------------------------------------------- */

/* Runs with the SUBINTERPRETER active. `self` is a PyLong holding the
 * handle index (the "closure over a host-side context id": the C function
 * object carries the handle, the handle carries context_id — sandboxed
 * code cannot alter either).
 *
 * Boundary discipline:
 *   sandbox kwargs --pd_encode (sub active)--> C buffer
 *     --swap to main--> pd_decode --> handler(context_id, action, kwargs)
 *     result --pd_encode (main active)--> C buffer
 *     --swap to sub--> pd_decode --> returned to sandboxed code.
 * Handler failures cross as TEXT ONLY: the host exception is stringified
 * and destroyed while MAIN is active; the sandbox gets a fresh
 * RuntimeError with that string. No exception object, no traceback, no
 * chaining crosses the boundary (information-disclosure control). */
static PyObject *sandbox_rpc(PyObject *self, PyObject *args,
                             PyObject *kwargs) {
    long idx = PyLong_AsLong(self);
    if (idx < 0 || idx >= SANDBOX_MAX_HANDLES ||
        !sandbox_handles[idx].in_use) {
        PyErr_SetString(PyExc_RuntimeError, "rpc: stale sandbox handle");
        return NULL;
    }
    sandbox_handle *h = &sandbox_handles[idx];
    if (PyThreadState_Get() != h->tstate) {
        PyErr_SetString(PyExc_RuntimeError,
                        "rpc: called from the wrong interpreter");
        return NULL;
    }
    if (h->in_rpc) {
        PyErr_SetString(PyExc_RuntimeError, "rpc: re-entrant call");
        return NULL;
    }
    if (h->closing) {
        PyErr_SetString(PyExc_RuntimeError, "rpc: the sandbox is closing");
        return NULL;
    }

    /* Parsing the action can run the sandbox's codec error handler (a str
     * with a lone surrogate); that is sandboxed code, metered, and the
     * action must still match an allowed one exactly. */
    const char *action;
    if (!PyArg_ParseTuple(args, "s:rpc", &action)) {
        return NULL;
    }

    /* Capability gate: enforced HERE, before the handler is reached. */
    if (!action_is_allowed(h, action)) {
        PyErr_Format(PyExc_PermissionError,
                     "rpc: action '%.100s' is not in the capability's "
                     "allowed_actions", action);
        return NULL;
    }
    if (h->rpc_handler == NULL) {
        PyErr_SetString(PyExc_RuntimeError,
                        "rpc: no handler was provided at spawn time");
        return NULL;
    }

    /* Encode sandbox-side kwargs (sub active). */
    char errtext[1024];
    pd_buf req = {0};
    if (kwargs != NULL) {
        if (pd_encode(kwargs, &req, errtext, sizeof(errtext), 0) != 0) {
            free(req.buf);
            PyErr_Format(PyExc_TypeError, "rpc arguments: %s", errtext);
            return NULL;
        }
    } else {
        pd_write(&req, "M", 1);
        pd_write_u32(&req, 0);
    }

    /* --- Cross to the MAIN interpreter --- */
    h->in_rpc = 1;
    activate_main(h->main_tstate);

    int failed = 0;
    pd_buf resp = {0};
    {
        const uint8_t *p = req.buf;
        PyObject *kw_main = pd_decode(&p, req.buf + req.len, 0);
        PyObject *result = NULL;
        if (kw_main == NULL) {
            capture_error_text(errtext, sizeof(errtext));
            failed = 1;
        }
        else {
            /* The call holds its own reference to the handler, as every
             * caller of a callable must. */
            PyObject *handler = Py_NewRef(h->rpc_handler);
            result = PyObject_CallFunction(handler, "ssO",
                                           h->context_id, action, kw_main);
            Py_DECREF(handler);
            Py_DECREF(kw_main);
            if (result == NULL) {
                /* TEXT ONLY: stringify + destroy the host exception while
                 * main is active. */
                capture_error_text(errtext, sizeof(errtext));
                failed = 1;
            }
            else {
                if (pd_encode(result, &resp, errtext, sizeof(errtext), 0)
                        != 0) {
                    failed = 1; /* errtext carries type name only */
                }
                Py_DECREF(result);
            }
        }
    }

    /* --- Back to the sandbox --- */
    activate_sandbox(h);
    h->in_rpc = 0;
    free(req.buf);

    if (failed) {
        free(resp.buf);
        PyErr_Format(PyExc_RuntimeError, "rpc failed: %s", errtext);
        return NULL;
    }

    const uint8_t *p = resp.buf;
    PyObject *out = pd_decode(&p, resp.buf + resp.len, 0);
    free(resp.buf);
    return out;
}

static PyMethodDef sandbox_rpc_def = {
    "rpc", (PyCFunction)(void (*)(void))sandbox_rpc,
    METH_VARARGS | METH_KEYWORDS,
    "rpc(action, **kwargs) -> plain data\n"
    "Host-validated privileged operation. `action` must be in the\n"
    "capability's allowed_actions; arguments and result are plain data\n"
    "(None/bool/int/float/str/list/dict) deep-copied across the\n"
    "interpreter boundary."
};

/* The handle table and the hash registry are the host's: every function
 * of this module refuses outside the main interpreter, whichever way a
 * sandbox might have reached it. */
static int require_main(void) {
    if (PyInterpreterState_Get() == PyInterpreterState_Main()) {
        return 0;
    }
    PyErr_SetString(PyExc_PermissionError,
                    "_basilisk_sandbox is only available in the main "
                    "interpreter");
    return -1;
}

/* CPython keeps a copy of the sys module's first dict, and
 * _imp.create_builtin() of "sys" writes that copy back into sys (a sandbox
 * can lift the check that otherwise refuses this reload). The copy is the
 * one dict besides sys.__dict__ that holds sys's own function objects, so
 * it is found by one of them. */
typedef struct {
    PyObject *sysdict; /* sys.__dict__ */
    PyObject *key;     /* "exit" */
    PyObject *marker;  /* sys.exit, in both dicts */
    PyObject *copy;    /* the copy, once found (strong reference) */
} sys_copy_search;

static int find_sys_copy(PyObject *obj, void *arg) {
    sys_copy_search *s = arg;
    if (obj == s->sysdict || !PyDict_CheckExact(obj)) {
        return 1; /* go on */
    }
    PyObject *value = PyDict_GetItemWithError(obj, s->key);
    if (value == NULL) {
        PyErr_Clear();
        return 1;
    }
    if (value != s->marker) {
        return 1;
    }
    s->copy = Py_NewRef(obj);
    return 0; /* found: stop */
}

/* sys functions that reach past the interpreter without an audit event:
 * allocator statistics written straight to the C stderr, a block count
 * summed over all interpreters, and the runtime-wide perf trampoline
 * (absent on WASI). They leave both sys and CPython's copy of its dict,
 * so that no reload of sys brings them back. Runs before any sandboxed
 * code, with the new interpreter active. */
static int remove_unaudited_sys_functions(void) {
    static const char *const names[] = {
        "_debugmallocstats", "getallocatedblocks",
        "activate_stack_trampoline", "deactivate_stack_trampoline",
        "is_stack_trampoline_active", NULL};
    PyObject *sysmod = PyImport_ImportModule("sys");
    if (sysmod == NULL) {
        return -1;
    }
    sys_copy_search s = {PyModule_GetDict(sysmod),
                         PyUnicode_InternFromString("exit"),
                         PySys_GetObject("exit"), NULL};
    if (s.key != NULL && s.marker != NULL) {
        PyUnstable_GC_VisitObjects(find_sys_copy, &s);
    }
    int rc = 0;
    if (s.copy == NULL) {
        if (!PyErr_Occurred()) {
            PyErr_SetString(PyExc_RuntimeError,
                            "the copy of sys's dict was not found");
        }
        rc = -1;
    }
    for (int i = 0; rc == 0 && names[i] != NULL; i++) {
        if (PyDict_PopString(s.sysdict, names[i], NULL) < 0 ||
            PyDict_PopString(s.copy, names[i], NULL) < 0) {
            rc = -1;
        }
    }
    Py_XDECREF(s.copy);
    Py_XDECREF(s.key);
    Py_DECREF(sysmod);
    return rc;
}

static PyObject *sandbox_spawn(PyObject *self, PyObject *args) {
    if (require_main() != 0) {
        return NULL;
    }
    const char *source;
    const char *content_hash;
    const char *context_id = "";
    PyObject *allowed_actions = NULL; /* sequence of str, or None */
    PyObject *rpc_handler = NULL;     /* callable, or None */
    unsigned long long budget = SANDBOX_DEFAULT_BUDGET;
    unsigned long long memory_limit = SANDBOX_DEFAULT_MEMORY;

    /* "s" (not "s#"): rejects embedded NULs, so the bytes we hash are
     * exactly the bytes PyRun_String will execute. */
    if (!PyArg_ParseTuple(args, "ss|sOOKK", &source, &content_hash,
                          &context_id, &allowed_actions, &rpc_handler,
                          &budget, &memory_limit)) {
        return NULL;
    }
    size_t source_len = strlen(source);

    if (rpc_handler == Py_None) {
        rpc_handler = NULL;
    }
    if (rpc_handler != NULL && !PyCallable_Check(rpc_handler)) {
        PyErr_SetString(PyExc_TypeError, "rpc_handler must be callable");
        return NULL;
    }
    if (strlen(context_id) >= SANDBOX_MAX_CONTEXT_ID) {
        PyErr_Format(PyExc_ValueError, "context_id longer than %d",
                     SANDBOX_MAX_CONTEXT_ID - 1);
        return NULL;
    }

    /* --- 1. Hash verification, BEFORE any interpreter work --- */
    char wanted[65];
    if (normalize_hash(content_hash, wanted) != 0) {
        PyErr_SetString(PyExc_ValueError,
                        "content_hash must be 64 hex characters (sha256)");
        return NULL;
    }

    char actual[65];
    sha256_hex((const uint8_t *)source, (size_t)source_len, actual);
    if (strcmp(actual, wanted) != 0) {
        PyErr_Format(PyExc_PermissionError,
                     "refusing to spawn: content hash mismatch "
                     "(source hashes to %s)", actual);
        return NULL;
    }
    if (!hash_is_approved(wanted)) {
        PyErr_SetString(PyExc_PermissionError,
                        "refusing to spawn: content hash is not in the "
                        "approved-hash registry");
        return NULL;
    }
    if (ensure_audit_hook() != 0 || ensure_memory_cap() != 0) {
        return NULL;
    }

    /* --- 2. Allocate a handle --- */
    int idx = -1;
    for (int i = 0; i < SANDBOX_MAX_HANDLES; i++) {
        if (!sandbox_handles[i].in_use) {
            idx = i;
            break;
        }
    }
    if (idx < 0) {
        PyErr_Format(PyExc_RuntimeError,
                     "sandbox handle table exhausted (%d live interpreters); "
                     "close_subinterpreter() the ones you are done with",
                     SANDBOX_MAX_HANDLES);
        return NULL;
    }
    sandbox_handle *h = &sandbox_handles[idx];

    /* --- 2b. Capability data: copy into plain C storage (main active) --- */
    h->n_allowed_actions = 0;
    if (allowed_actions != NULL && allowed_actions != Py_None) {
        PyObject *seq = PySequence_Fast(allowed_actions,
                                        "allowed_actions must be a sequence");
        if (seq == NULL) {
            return NULL;
        }
        Py_ssize_t n = PySequence_Fast_GET_SIZE(seq);
        if (n > SANDBOX_MAX_ACTIONS) {
            Py_DECREF(seq);
            PyErr_Format(PyExc_ValueError, "more than %d allowed_actions",
                         SANDBOX_MAX_ACTIONS);
            return NULL;
        }
        for (Py_ssize_t i = 0; i < n; i++) {
            PyObject *item = PySequence_Fast_GET_ITEM(seq, i); /* borrowed */
            const char *s = PyUnicode_Check(item) ? PyUnicode_AsUTF8(item)
                                                  : NULL;
            if (s == NULL || strlen(s) >= SANDBOX_MAX_ACTION_LEN) {
                Py_DECREF(seq);
                PyErr_SetString(PyExc_ValueError,
                                "allowed_actions entries must be str "
                                "shorter than 64 chars");
                return NULL;
            }
            strcpy(h->allowed_actions[h->n_allowed_actions++], s);
        }
        Py_DECREF(seq);
    }
    strcpy(h->context_id, context_id);
    h->rpc_handler = rpc_handler; /* owned by MAIN interpreter */
    Py_XINCREF(h->rpc_handler);
    h->in_rpc = 0;
    h->closing = 0;
    h->budget = (uint64_t)budget;
    /* Fresh for every spawn: nothing is carried over from the handle's
     * last sandbox. Charged, but not capped, while CPython creates the
     * interpreter and spawn bootstraps it. */
    h->memory = (sandbox_memory){0, SIZE_MAX, 0};

    /* --- 3. Create the isolated subinterpreter --- */
    PyThreadState *main_ts = PyThreadState_Get();
    h->main_tstate = main_ts;
    PyThreadState *sub_ts = NULL;
    PyInterpreterConfig config = sandbox_interp_config();

    sandbox_creating = 1;
    use_memory_of(&h->memory);
    PyStatus status = Py_NewInterpreterFromConfig(&sub_ts, &config);
    sandbox_creating = 0;
    if (PyStatus_Exception(status)) {
        /* No interpreter was created; we are still on main. */
        activate_main(main_ts);
        Py_XDECREF(h->rpc_handler);
        h->rpc_handler = NULL;
        PyErr_Format(PyExc_RuntimeError,
                     "failed to create subinterpreter: %s",
                     status.err_msg ? status.err_msg : "unknown error");
        return NULL;
    }
    /* From here the SUBinterpreter is active until we swap back. */
    h->in_use = 1;
    h->tstate = sub_ts;
    h->globals = NULL;

    char errbuf[1024];

    /* --- 4. Minimal bootstrap: no import paths into host-visible files,
     * and no standard streams (CPython opened them on file descriptors 0-2
     * while it created the interpreter; print() without a stream does
     * nothing). Frozen/builtin modules remain importable via
     * sys.meta_path; that is the intended surface (see audit addendum
     * section C/D). --- */
    {
        static const char *const streams[] = {
            "stdin", "stdout", "stderr",
            "__stdin__", "__stdout__", "__stderr__", NULL};
        PyObject *sys_path = PyList_New(0);
        int rc = sys_path != NULL ? PySys_SetObject("path", sys_path) : -1;
        Py_XDECREF(sys_path);
        for (int i = 0; rc == 0 && streams[i] != NULL; i++) {
            rc = PySys_SetObject(streams[i], Py_None);
        }
        if (rc == 0) {
            rc = remove_unaudited_sys_functions();
        }
        if (rc != 0) {
            capture_error_text(errbuf, sizeof(errbuf));
            teardown_handle(h, main_ts);
            PyErr_Format(PyExc_RuntimeError,
                         "sandbox bootstrap failed: %s", errbuf);
            return NULL;
        }
    }

    /* --- 4b. Inject the rpc() builtin (sandbox-owned C function object
     * closed over the handle index; see sandbox_rpc). Injected into the
     * sandbox's __builtins__ so it is reachable without any import — and
     * while sandboxed code can shadow the NAME, it cannot forge the
     * capability, which lives host-side in the handle. --- */
    {
        PyObject *idx_obj = PyLong_FromLong(idx);
        PyObject *rpc_fn =
            idx_obj ? PyCFunction_New(&sandbox_rpc_def, idx_obj) : NULL;
        Py_XDECREF(idx_obj); /* PyCFunction_New holds its own reference */
        int rc = -1;
        if (rpc_fn != NULL) {
            rc = PyDict_SetItemString(PyEval_GetBuiltins(), "rpc", rpc_fn);
            Py_DECREF(rpc_fn);
        }
        if (rc != 0) {
            capture_error_text(errbuf, sizeof(errbuf));
            teardown_handle(h, main_ts);
            PyErr_Format(PyExc_RuntimeError,
                         "sandbox rpc injection failed: %s", errbuf);
            return NULL;
        }
    }

    /* --- 4c. Instruction metering: create the sandbox-owned
     * BudgetExceeded class (also exposed via __builtins__ so sandboxed
     * code can name it), then arm the meter BEFORE the untrusted source
     * runs. budget == 0 (explicit, host-only choice) leaves the meter
     * off. --- */
    if (budget != 0) {
        PyObject *exc = PyErr_NewExceptionWithDoc(
            "sandbox.BudgetExceeded",
            "Raised by the interpreter when the sandbox's deterministic "
            "bytecode-instruction budget is exhausted. Re-raised on every "
            "subsequent instruction, so it cannot be usefully caught.",
            NULL, NULL);
        int rc = -1;
        if (exc != NULL) {
            rc = PyDict_SetItemString(PyEval_GetBuiltins(),
                                      "BudgetExceeded", exc);
        }
        if (rc != 0) {
            Py_XDECREF(exc);
            capture_error_text(errbuf, sizeof(errbuf));
            teardown_handle(h, main_ts);
            PyErr_Format(PyExc_RuntimeError,
                         "sandbox meter setup failed: %s", errbuf);
            return NULL;
        }
        /* The meter takes its own strong ref; ours is dropped. */
        _PyBasilisk_MeterEnable(sub_ts, (uint64_t)budget, exc);
        Py_DECREF(exc);
    }

    /* --- 5. Execute the (hash-verified) source in a fresh namespace --- */
    {
        PyObject *globals = PyDict_New();
        PyObject *mod_name =
            globals ? PyUnicode_FromString("__sandbox__") : NULL;
        int setup_ok =
            mod_name != NULL &&
            PyDict_SetItemString(globals, "__name__", mod_name) == 0 &&
            PyDict_SetItemString(globals, "__builtins__",
                                 PyEval_GetBuiltins()) == 0;
        Py_XDECREF(mod_name);
        if (!setup_ok) {
            Py_XDECREF(globals);
            capture_error_text(errbuf, sizeof(errbuf));
            teardown_handle(h, main_ts);
            PyErr_Format(PyExc_RuntimeError,
                         "sandbox namespace setup failed: %s", errbuf);
            return NULL;
        }

        /* The cap applies from the first line of the sandbox's code. */
        if (memory_limit != 0) {
            h->memory.limit = memory_limit < SIZE_MAX ? (size_t)memory_limit
                                                      : SIZE_MAX;
        }
        PyObject *result = PyRun_String(source, Py_file_input,
                                        globals, globals);
        if (result == NULL) {
            capture_error_text(errbuf, sizeof(errbuf));
            report_spent_budget(h, errbuf, sizeof(errbuf));
            report_memory_cap(h, errbuf, sizeof(errbuf));
            Py_DECREF(globals);
            teardown_handle(h, main_ts);
            /* Plain-data boundary: only the TEXT of the sandbox error
             * crosses back into the host interpreter. */
            PyErr_Format(PyExc_RuntimeError,
                         "sandboxed code raised: %s", errbuf);
            return NULL;
        }
        Py_DECREF(result);
        h->globals = globals; /* kept for Phase 3 entry-point calls */
    }

    /* --- 6. Back to the host interpreter --- */
    activate_main(main_ts);
    return PyLong_FromLong(idx);
}

static PyObject *sandbox_close(PyObject *self, PyObject *args) {
    if (require_main() != 0) {
        return NULL;
    }
    int idx;
    if (!PyArg_ParseTuple(args, "i", &idx)) {
        return NULL;
    }
    if (idx < 0 || idx >= SANDBOX_MAX_HANDLES ||
        !sandbox_handles[idx].in_use) {
        PyErr_Format(PyExc_ValueError, "invalid sandbox handle %d", idx);
        return NULL;
    }
    if (sandbox_handles[idx].in_rpc) {
        /* An rpc() is suspended inside this interpreter; ending it now
         * would crash when the rpc call frame resumes. */
        PyErr_Format(PyExc_RuntimeError,
                     "cannot close sandbox %d during one of its rpc calls",
                     idx);
        return NULL;
    }
    teardown_handle(&sandbox_handles[idx], sandbox_handles[idx].main_tstate);
    Py_RETURN_NONE;
}

/* call_in_subinterpreter(handle, function_name, kwargs=None) -> plain data
 *
 * Calls a top-level function defined by the sandboxed source and returns
 * its result ACROSS the plain-data boundary: kwargs are encoded with the
 * main interpreter active and decoded inside the sandbox; the result is
 * encoded inside the sandbox and decoded (materialized via the C API, per
 * the agreed design — no json module involved) with main active. Sandbox
 * exceptions cross as text-only RuntimeError. */
static PyObject *sandbox_call(PyObject *self, PyObject *args) {
    if (require_main() != 0) {
        return NULL;
    }
    int idx;
    const char *func_name;
    PyObject *kwargs = NULL;
    if (!PyArg_ParseTuple(args, "is|O", &idx, &func_name, &kwargs)) {
        return NULL;
    }
    if (kwargs == Py_None) {
        kwargs = NULL;
    }
    if (kwargs != NULL && !PyDict_CheckExact(kwargs)) {
        PyErr_SetString(PyExc_TypeError, "kwargs must be a dict or None");
        return NULL;
    }
    if (idx < 0 || idx >= SANDBOX_MAX_HANDLES ||
        !sandbox_handles[idx].in_use) {
        PyErr_Format(PyExc_ValueError, "invalid sandbox handle %d", idx);
        return NULL;
    }
    sandbox_handle *h = &sandbox_handles[idx];
    if (PyThreadState_Get() != h->main_tstate) {
        PyErr_SetString(PyExc_RuntimeError,
                        "call_in_subinterpreter: main interpreter only");
        return NULL;
    }
    if (h->in_rpc) {
        PyErr_SetString(PyExc_RuntimeError,
                        "call_in_subinterpreter: re-entrant call");
        return NULL;
    }

    char errtext[1024];

    /* Encode kwargs with MAIN active. */
    pd_buf req = {0};
    if (kwargs != NULL) {
        if (pd_encode(kwargs, &req, errtext, sizeof(errtext), 0) != 0) {
            free(req.buf);
            PyErr_Format(PyExc_TypeError, "call arguments: %s", errtext);
            return NULL;
        }
    } else {
        pd_write(&req, "M", 1);
        pd_write_u32(&req, 0);
    }

    /* --- Into the sandbox --- */
    activate_sandbox(h);
    h->memory.refused = 0;

    int failed = 0;
    pd_buf resp = {0};
    {
        /* The entry point is held by a strong reference for the whole call:
         * sandboxed code that runs in the call can remove the name from its
         * globals. Only plain Python functions are entry points, so no C
         * callable that relies on its caller to keep its owner alive is
         * ever called from here. The lookup itself can run a key's __eq__:
         * sandboxed code, metered like the call. */
        PyObject *func = NULL;
        if (PyDict_GetItemStringRef(h->globals, func_name, &func) < 0) {
            PyErr_Clear();
        }
        if (func == NULL || !PyFunction_Check(func)) {
            snprintf(errtext, sizeof(errtext),
                     "sandbox has no function named '%.100s'", func_name);
            failed = 1;
        }
        else {
            const uint8_t *p = req.buf;
            PyObject *kw_sub = pd_decode(&p, req.buf + req.len, 0);
            PyObject *empty = kw_sub ? PyTuple_New(0) : NULL;
            PyObject *result =
                empty ? PyObject_Call(func, empty, kw_sub) : NULL;
            Py_XDECREF(empty);
            Py_XDECREF(kw_sub);
            if (result == NULL) {
                capture_error_text(errtext, sizeof(errtext));
                report_spent_budget(h, errtext, sizeof(errtext));
                report_memory_cap(h, errtext, sizeof(errtext));
                failed = 1;
            }
            else {
                if (pd_encode(result, &resp, errtext, sizeof(errtext), 0)
                        != 0) {
                    failed = 1; /* type name only, never the value */
                }
                Py_DECREF(result);
            }
        }
        Py_XDECREF(func); /* the sandbox's object: released while active */
    }

    /* --- Back to main --- */
    activate_main(h->main_tstate);
    free(req.buf);

    if (failed) {
        free(resp.buf);
        PyErr_Format(PyExc_RuntimeError, "sandboxed call raised: %s",
                     errtext);
        return NULL;
    }

    const uint8_t *p = resp.buf;
    PyObject *out = pd_decode(&p, resp.buf + resp.len, 0);
    free(resp.buf);
    if (out == NULL) {
        /* As text, like every other failure of a sandboxed call. */
        capture_error_text(errtext, sizeof(errtext));
        PyErr_Format(PyExc_RuntimeError,
                     "sandboxed call result could not be decoded: %s",
                     errtext);
    }
    return out;
}

static PyObject *sandbox_approve_hash(PyObject *self, PyObject *args) {
    if (require_main() != 0) {
        return NULL;
    }
    const char *hex;
    if (!PyArg_ParseTuple(args, "s", &hex)) {
        return NULL;
    }
    char norm[65];
    if (normalize_hash(hex, norm) != 0) {
        PyErr_SetString(PyExc_ValueError,
                        "content_hash must be 64 hex characters (sha256)");
        return NULL;
    }
    if (hash_is_approved(norm)) {
        Py_RETURN_NONE;
    }
    if (n_approved_hashes >= SANDBOX_MAX_HASHES) {
        PyErr_Format(PyExc_RuntimeError,
                     "approved-hash registry full (%d)", SANDBOX_MAX_HASHES);
        return NULL;
    }
    memcpy(approved_hashes[n_approved_hashes], norm, 65);
    n_approved_hashes++;
    Py_RETURN_NONE;
}

static PyObject *sandbox_revoke_hash(PyObject *self, PyObject *args) {
    if (require_main() != 0) {
        return NULL;
    }
    const char *hex;
    if (!PyArg_ParseTuple(args, "s", &hex)) {
        return NULL;
    }
    char norm[65];
    if (normalize_hash(hex, norm) != 0) {
        PyErr_SetString(PyExc_ValueError,
                        "content_hash must be 64 hex characters (sha256)");
        return NULL;
    }
    for (int i = 0; i < n_approved_hashes; i++) {
        if (strcmp(approved_hashes[i], norm) == 0) {
            memmove(&approved_hashes[i], &approved_hashes[i + 1],
                    (size_t)(n_approved_hashes - i - 1) * 65);
            n_approved_hashes--;
            Py_RETURN_NONE;
        }
    }
    Py_RETURN_NONE;
}

/* sha256 of a str — exposed so host code / tests can compute content
 * hashes without hashlib (which is not compiled into this build). */
static PyObject *sandbox_sha256(PyObject *self, PyObject *args) {
    if (require_main() != 0) {
        return NULL;
    }
    const char *data;
    Py_ssize_t len;
    if (!PyArg_ParseTuple(args, "s#", &data, &len)) {
        return NULL;
    }
    char hex[65];
    sha256_hex((const uint8_t *)data, (size_t)len, hex);
    return PyUnicode_FromString(hex);
}

/* Wasm linear-memory size in 64 KiB pages (0 off-wasm). For the Phase 2
 * memory soak measurements: linear memory never shrinks, so this IS the
 * high-water mark. */
static PyObject *sandbox_memory_pages(PyObject *self, PyObject *args) {
    if (require_main() != 0) {
        return NULL;
    }
#if defined(__wasm__)
    return PyLong_FromLong((long)__builtin_wasm_memory_size(0));
#else
    return PyLong_FromLong(0);
#endif
}

static PyMethodDef sandbox_methods[] = {
    {"spawn_subinterpreter", sandbox_spawn, METH_VARARGS,
     "spawn_subinterpreter(source_code, content_hash, context_id='',\n"
     "    allowed_actions=(), rpc_handler=None, budget=10_000_000,\n"
     "    memory_limit=64 MiB) -> handle\n"
     "Verify hash against the approved registry, spawn an isolated\n"
     "subinterpreter and execute source_code in it."},
    {"close_subinterpreter", sandbox_close, METH_VARARGS,
     "close_subinterpreter(handle)\nTear down the subinterpreter; its "
     "objects are freed."},
    {"call_in_subinterpreter", sandbox_call, METH_VARARGS,
     "call_in_subinterpreter(handle, function_name, kwargs=None) -> plain "
     "data\nCall a top-level function defined by the sandboxed source; "
     "arguments and result cross as deep-copied plain data."},
    {"approve_hash", sandbox_approve_hash, METH_VARARGS,
     "approve_hash(content_hash)\nAdd a sha256 hex digest to the "
     "approved-hash registry."},
    {"revoke_hash", sandbox_revoke_hash, METH_VARARGS,
     "revoke_hash(content_hash)\nRemove a digest from the registry."},
    {"sha256", sandbox_sha256, METH_VARARGS,
     "sha256(text) -> hex digest of the UTF-8 encoding of text."},
    {"wasm_memory_pages", sandbox_memory_pages, METH_NOARGS,
     "Current wasm linear memory size in 64 KiB pages (0 off-wasm)."},
    {NULL, NULL, 0, NULL}
};

/* Main-interpreter-only guard (security invariant 3 in the header). It is
 * the create slot, not the exec slot, because _imp.create_builtin() creates
 * a module without running its exec slots; and it does not rely on
 * Py_MOD_MULTIPLE_INTERPRETERS_NOT_SUPPORTED, which a sandbox can lift for
 * itself with _imp._override_multi_interp_extensions_check(). */
static PyObject *sandbox_create(PyObject *spec, PyModuleDef *def) {
    if (PyInterpreterState_Get() != PyInterpreterState_Main()) {
        PyErr_SetString(PyExc_ImportError,
                        "_basilisk_sandbox is only available in the main "
                        "interpreter");
        return NULL;
    }
    PyObject *name = PyObject_GetAttrString(spec, "name");
    if (name == NULL) {
        return NULL;
    }
    PyObject *module = PyModule_NewObject(name);
    Py_DECREF(name);
    return module;
}

static PyModuleDef_Slot sandbox_slots[] = {
    {Py_mod_create, sandbox_create},
    {Py_mod_multiple_interpreters, Py_MOD_PER_INTERPRETER_GIL_SUPPORTED},
    {0, NULL}
};

static struct PyModuleDef sandbox_module = {
    PyModuleDef_HEAD_INIT, "_basilisk_sandbox",
    "Basilisk subinterpreter sandbox primitive (host side).",
    0, sandbox_methods, sandbox_slots, NULL, NULL, NULL
};

PyObject *PyInit__basilisk_sandbox(void) {
    return PyModuleDef_Init(&sandbox_module);
}
