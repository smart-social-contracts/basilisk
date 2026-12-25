/*
 * Custom CPython module configuration for IC canisters (wasm32-wasip1).
 *
 * This replaces the stock config.o from libpython3.13.a to control which
 * built-in extension modules are linked into the final wasm binary.
 *
 * Includes all CPython internal modules needed for Py_Initialize and basic
 * canister operation. Only heavy modules with external library dependencies
 * are excluded (_decimal/libmpdec, pyexpat/libexpat, _hashlib/HACL*).
 *
 * See CPYTHON_MIGRATION_NOTES.md section 7 for details.
 */

#include "Python.h"

/* --- Forward declarations for all included modules --- */

/* Core modules required by Py_Initialize / importlib bootstrap */
extern PyObject* PyInit__io(void);
extern PyObject* PyInit__abc(void);
extern PyObject* PyInit__codecs(void);
extern PyObject* PyInit__functools(void);
extern PyObject* PyInit__stat(void);
extern PyObject* PyInit__string(void);
extern PyObject* PyInit__struct(void);
/* _thread stubbed — IC is single-threaded */
extern PyObject* PyInit__typing(void);
extern PyObject* PyInit__weakref(void);
extern PyObject* PyInit_atexit(void);
extern PyObject* PyInit_errno(void);
extern PyObject* PyInit_gc(void);

/* --- Shared slot table for stateless multi-phase (PEP 489) stub modules ---
 *
 * All Basilisk stub modules use multi-phase init and declare
 * Py_MOD_PER_INTERPRETER_GIL_SUPPORTED so they are importable inside
 * isolated subinterpreters (the sandbox primitive). Single-phase modules
 * (m_size = -1, PyModule_Create in PyInit_*) are REFUSED by the import
 * system under check_multi_interp_extensions=1 — which the sandbox config
 * mandates. Keep every stub here multi-phase.
 */
static PyModuleDef_Slot _basilisk_stateless_stub_slots[] = {
    {Py_mod_multiple_interpreters, Py_MOD_PER_INTERPRETER_GIL_SUPPORTED},
    {0, NULL}
};

/* Minimal _signal stub — signalmodule.o removed to save ~179K.
 * All stubs in C to guarantee correct ABI (especially PyStatus).
 * Multi-phase (PEP 489), stateless: safe in subinterpreters.
 */
static PyMethodDef _signal_stub_methods[] = {{NULL, NULL, 0, NULL}};
static struct PyModuleDef _signal_stub_module = {
    PyModuleDef_HEAD_INIT, "_signal", NULL, 0, _signal_stub_methods,
    _basilisk_stateless_stub_slots, NULL, NULL, NULL
};
static PyObject* PyInit__signal(void) {
    return PyModuleDef_Init(&_signal_stub_module);
}

/* Signal internal stubs */
int _PySignal_Init(int install_signal_handlers) { return 0; }
void _PySignal_Fini(void) {}
int PyErr_CheckSignals(void) { return 0; }
int _PyErr_CheckSignalsTstate(void *tstate) { return 0; }
int _PyOS_InterruptOccurred(void *tstate) { return 0; }
int PyErr_SetInterruptEx(int signum) { return 0; }

/* Faulthandler internal stubs (config.faulthandler=0 on WASI) */
PyStatus _PyFaulthandler_Init(int enable) {
    PyStatus status = {0};
    return status;
}
void _PyFaulthandler_Fini(void) {}

/* Perf trampoline stubs (Linux-only, N/A on IC) */
int _PyPerfTrampoline_Init(int activate) { return 0; }
int _PyPerfTrampoline_Fini(void) { return 0; }
void _PyPerfTrampoline_FreeArenas(void) {}

/* Enhanced posix stub — posixmodule.o removed to save ~457K.
 * Provides real filesystem access via ic-wasi-polyfill's virtual filesystem,
 * in the main interpreter only.
 *
 * ic-wasi-polyfill (already a dependency) intercepts all WASI syscalls and
 * provides a virtual in-memory filesystem. This stub forwards key posix
 * operations to standard C library functions, which the WASI SDK maps to
 * WASI syscalls intercepted by the polyfill.
 *
 * Only commonly-needed operations are implemented. The full posixmodule.o
 * (~457K) contains hundreds of functions (fork, exec, pipe, chmod, etc.)
 * that are irrelevant on the IC.
 *
 * See CPYTHON_MIGRATION_NOTES.md section 9 for details.
 */

#include <errno.h>
#include <sys/stat.h>
#include <dirent.h>
#include <unistd.h>
#include <stdio.h>
#include <string.h>

/* --- per-module state (PEP 489/3121) ---
 * The stat_result type lives in per-module-instance state rather than a C
 * static, so each (sub)interpreter importing posix gets its own type object.
 * A C-static type here was the audit's flagged isolation leak. */
typedef struct {
    PyObject *StatResultType;
} posix_state;

static inline posix_state* get_posix_state(PyObject *module) {
    void *state = PyModule_GetState(module);
    assert(state != NULL);
    return (posix_state *)state;
}

static PyStructSequence_Field stat_result_fields[] = {
    {"st_mode",  "protection bits"},
    {"st_ino",   "inode"},
    {"st_dev",   "device"},
    {"st_nlink", "number of hard links"},
    {"st_uid",   "user ID of owner"},
    {"st_gid",   "group ID of owner"},
    {"st_size",  "total size, in bytes"},
    {"st_atime", "time of last access"},
    {"st_mtime", "time of last modification"},
    {"st_ctime", "time of last change"},
    {0}
};

static PyStructSequence_Desc stat_result_desc = {
    "posix.stat_result",
    NULL,
    stat_result_fields,
    10
};

static PyObject* _make_stat_result(PyTypeObject *stat_result_type, const struct stat *st) {
    PyObject *v = PyStructSequence_New(stat_result_type);
    if (!v) return NULL;
    PyStructSequence_SET_ITEM(v, 0, PyLong_FromLong(st->st_mode));
    PyStructSequence_SET_ITEM(v, 1, PyLong_FromUnsignedLongLong(st->st_ino));
    PyStructSequence_SET_ITEM(v, 2, PyLong_FromUnsignedLongLong(st->st_dev));
    PyStructSequence_SET_ITEM(v, 3, PyLong_FromLong(st->st_nlink));
    PyStructSequence_SET_ITEM(v, 4, PyLong_FromLong(st->st_uid));
    PyStructSequence_SET_ITEM(v, 5, PyLong_FromLong(st->st_gid));
    PyStructSequence_SET_ITEM(v, 6, PyLong_FromLongLong(st->st_size));
    PyStructSequence_SET_ITEM(v, 7, PyFloat_FromDouble(
        (double)st->st_atim.tv_sec + (double)st->st_atim.tv_nsec * 1e-9));
    PyStructSequence_SET_ITEM(v, 8, PyFloat_FromDouble(
        (double)st->st_mtim.tv_sec + (double)st->st_mtim.tv_nsec * 1e-9));
    PyStructSequence_SET_ITEM(v, 9, PyFloat_FromDouble(
        (double)st->st_ctim.tv_sec + (double)st->st_ctim.tv_nsec * 1e-9));
    if (PyErr_Occurred()) {
        Py_DECREF(v);
        return NULL;
    }
    return v;
}

/* The canister's filesystem holds the host's files: every function below
 * that reaches it refuses outside the main interpreter. The module itself
 * must still import there, as importlib's bootstrap imports it in every
 * interpreter. */
static int _posix_main_only(const char *function) {
    if (PyInterpreterState_Get() == PyInterpreterState_Main()) {
        return 0;
    }
    PyErr_Format(PyExc_PermissionError,
                 "posix.%s is not available outside the main interpreter",
                 function);
    return -1;
}

/* --- posix.stat(path, *, dir_fd=None, follow_symlinks=True) --- */
static PyObject* _posix_stat(PyObject *self, PyObject *args, PyObject *kwargs) {
    if (_posix_main_only("stat") < 0)
        return NULL;
    static char *kwlist[] = {"path", "dir_fd", "follow_symlinks", NULL};
    PyObject *path_obj;
    PyObject *dir_fd = Py_None;
    int follow_symlinks = 1;

    if (!PyArg_ParseTupleAndKeywords(args, kwargs, "O|Op", kwlist,
                                      &path_obj, &dir_fd, &follow_symlinks))
        return NULL;

    const char *path;
    if (PyUnicode_Check(path_obj)) {
        path = PyUnicode_AsUTF8(path_obj);
        if (!path) return NULL;
    } else {
        PyErr_SetString(PyExc_TypeError, "stat: path should be string");
        return NULL;
    }

    struct stat st;
    int ret;
    if (follow_symlinks) {
        ret = stat(path, &st);
    } else {
        ret = lstat(path, &st);
    }

    if (ret != 0) {
        PyErr_SetFromErrnoWithFilename(PyExc_OSError, path);
        return NULL;
    }

    /* self is the module object for module-level functions */
    return _make_stat_result((PyTypeObject *)get_posix_state(self)->StatResultType, &st);
}

/* --- posix.lstat(path, *, dir_fd=None) --- */
static PyObject* _posix_lstat(PyObject *self, PyObject *args, PyObject *kwargs) {
    if (_posix_main_only("lstat") < 0)
        return NULL;
    static char *kwlist[] = {"path", "dir_fd", NULL};
    PyObject *path_obj;
    PyObject *dir_fd = Py_None;

    if (!PyArg_ParseTupleAndKeywords(args, kwargs, "O|O", kwlist,
                                      &path_obj, &dir_fd))
        return NULL;

    const char *path;
    if (PyUnicode_Check(path_obj)) {
        path = PyUnicode_AsUTF8(path_obj);
        if (!path) return NULL;
    } else {
        PyErr_SetString(PyExc_TypeError, "lstat: path should be string");
        return NULL;
    }

    struct stat st;
    if (lstat(path, &st) != 0) {
        PyErr_SetFromErrnoWithFilename(PyExc_OSError, path);
        return NULL;
    }

    return _make_stat_result((PyTypeObject *)get_posix_state(self)->StatResultType, &st);
}

/* --- posix.getcwd() --- */
static PyObject* _posix_getcwd(PyObject *self, PyObject *args) {
    if (_posix_main_only("getcwd") < 0)
        return NULL;
    char buf[4096];
    if (getcwd(buf, sizeof(buf)) != NULL) {
        return PyUnicode_FromString(buf);
    }
    return PyUnicode_FromString("/");
}

/* --- posix.listdir(path='.') --- */
static PyObject* _posix_listdir(PyObject *self, PyObject *args) {
    if (_posix_main_only("listdir") < 0)
        return NULL;
    const char *path = ".";
    if (!PyArg_ParseTuple(args, "|s", &path))
        return NULL;

    DIR *dir = opendir(path);
    if (!dir) {
        PyErr_SetFromErrnoWithFilename(PyExc_OSError, path);
        return NULL;
    }

    PyObject *list = PyList_New(0);
    if (!list) {
        closedir(dir);
        return NULL;
    }

    struct dirent *entry;
    while ((entry = readdir(dir)) != NULL) {
        if (strcmp(entry->d_name, ".") == 0 || strcmp(entry->d_name, "..") == 0)
            continue;
        PyObject *name = PyUnicode_FromString(entry->d_name);
        if (!name) {
            Py_DECREF(list);
            closedir(dir);
            return NULL;
        }
        if (PyList_Append(list, name) < 0) {
            Py_DECREF(name);
            Py_DECREF(list);
            closedir(dir);
            return NULL;
        }
        Py_DECREF(name);
    }

    closedir(dir);
    return list;
}

/* --- posix.mkdir(path, mode=0o777, *, dir_fd=None) --- */
static PyObject* _posix_mkdir(PyObject *self, PyObject *args, PyObject *kwargs) {
    if (_posix_main_only("mkdir") < 0)
        return NULL;
    static char *kwlist[] = {"path", "mode", "dir_fd", NULL};
    const char *path;
    int mode = 0777;
    PyObject *dir_fd = Py_None;

    if (!PyArg_ParseTupleAndKeywords(args, kwargs, "s|iO", kwlist,
                                      &path, &mode, &dir_fd))
        return NULL;

    if (mkdir(path, (mode_t)mode) != 0) {
        PyErr_SetFromErrnoWithFilename(PyExc_OSError, path);
        return NULL;
    }

    Py_RETURN_NONE;
}

/* --- posix.unlink(path, *, dir_fd=None) --- */
static PyObject* _posix_unlink(PyObject *self, PyObject *args, PyObject *kwargs) {
    if (_posix_main_only("unlink") < 0)
        return NULL;
    static char *kwlist[] = {"path", "dir_fd", NULL};
    const char *path;
    PyObject *dir_fd = Py_None;

    if (!PyArg_ParseTupleAndKeywords(args, kwargs, "s|O", kwlist,
                                      &path, &dir_fd))
        return NULL;

    if (unlink(path) != 0) {
        PyErr_SetFromErrnoWithFilename(PyExc_OSError, path);
        return NULL;
    }

    Py_RETURN_NONE;
}

/* --- posix.rmdir(path, *, dir_fd=None) --- */
static PyObject* _posix_rmdir(PyObject *self, PyObject *args, PyObject *kwargs) {
    if (_posix_main_only("rmdir") < 0)
        return NULL;
    static char *kwlist[] = {"path", "dir_fd", NULL};
    const char *path;
    PyObject *dir_fd = Py_None;

    if (!PyArg_ParseTupleAndKeywords(args, kwargs, "s|O", kwlist,
                                      &path, &dir_fd))
        return NULL;

    if (rmdir(path) != 0) {
        PyErr_SetFromErrnoWithFilename(PyExc_OSError, path);
        return NULL;
    }

    Py_RETURN_NONE;
}

/* --- posix.rename(src, dst, *, src_dir_fd=None, dst_dir_fd=None) --- */
static PyObject* _posix_rename(PyObject *self, PyObject *args, PyObject *kwargs) {
    if (_posix_main_only("rename") < 0)
        return NULL;
    static char *kwlist[] = {"src", "dst", "src_dir_fd", "dst_dir_fd", NULL};
    const char *src;
    const char *dst;
    PyObject *src_dir_fd = Py_None;
    PyObject *dst_dir_fd = Py_None;

    if (!PyArg_ParseTupleAndKeywords(args, kwargs, "ss|OO", kwlist,
                                      &src, &dst, &src_dir_fd, &dst_dir_fd))
        return NULL;

    if (rename(src, dst) != 0) {
        PyErr_SetFromErrnoWithFilename(PyExc_OSError, src);
        return NULL;
    }

    Py_RETURN_NONE;
}

/* --- posix.fspath(path) --- */
static PyObject* _posix_fspath(PyObject *self, PyObject *args) {
    PyObject *path;
    if (!PyArg_ParseTuple(args, "O", &path)) return NULL;
    return PyOS_FSPath(path);
}

static PyMethodDef _posix_stub_methods[] = {
    {"stat",    (PyCFunction)_posix_stat,    METH_VARARGS | METH_KEYWORDS, NULL},
    {"lstat",   (PyCFunction)_posix_lstat,   METH_VARARGS | METH_KEYWORDS, NULL},
    {"getcwd",  _posix_getcwd,               METH_NOARGS, NULL},
    {"listdir", _posix_listdir,              METH_VARARGS, NULL},
    {"mkdir",   (PyCFunction)_posix_mkdir,   METH_VARARGS | METH_KEYWORDS, NULL},
    {"unlink",  (PyCFunction)_posix_unlink,  METH_VARARGS | METH_KEYWORDS, NULL},
    {"rmdir",   (PyCFunction)_posix_rmdir,   METH_VARARGS | METH_KEYWORDS, NULL},
    {"rename",  (PyCFunction)_posix_rename,  METH_VARARGS | METH_KEYWORDS, NULL},
    {"fspath",  _posix_fspath,               METH_VARARGS, NULL},
    {NULL, NULL, 0, NULL}
};
static int posix_exec(PyObject *module) {
    posix_state *state = get_posix_state(module);

    /* Per-module stat_result type: a fresh heap type per interpreter. */
    PyTypeObject *stat_result_type = PyStructSequence_NewType(&stat_result_desc);
    if (stat_result_type == NULL) {
        return -1;
    }
    state->StatResultType = (PyObject *)stat_result_type;

    /* Add stat_result type to module (needed by os.stat) */
    Py_INCREF(stat_result_type);
    if (PyModule_AddObject(module, "stat_result", (PyObject *)stat_result_type) < 0) {
        Py_DECREF(stat_result_type);
        return -1;
    }

    return 0;
}

static int posix_traverse(PyObject *module, visitproc visit, void *arg) {
    posix_state *state = (posix_state *)PyModule_GetState(module);
    if (state) {
        Py_VISIT(state->StatResultType);
    }
    return 0;
}

static int posix_clear(PyObject *module) {
    posix_state *state = (posix_state *)PyModule_GetState(module);
    if (state) {
        Py_CLEAR(state->StatResultType);
    }
    return 0;
}

static void posix_free(void *module) {
    posix_clear((PyObject *)module);
}

static PyModuleDef_Slot _posix_stub_slots[] = {
    {Py_mod_exec, posix_exec},
    {Py_mod_multiple_interpreters, Py_MOD_PER_INTERPRETER_GIL_SUPPORTED},
    {0, NULL}
};

static struct PyModuleDef _posix_stub_module = {
    PyModuleDef_HEAD_INIT, "posix", NULL, sizeof(posix_state),
    _posix_stub_methods, _posix_stub_slots,
    posix_traverse, posix_clear, posix_free
};

static PyObject* PyInit_posix(void) {
    return PyModuleDef_Init(&_posix_stub_module);
}

/* PyOS_FSPath — converts path-like object to string/bytes. */
PyObject* PyOS_FSPath(PyObject *path) {
    if (PyUnicode_Check(path)) {
        Py_INCREF(path);
        return path;
    }
    if (PyBytes_Check(path)) {
        Py_INCREF(path);
        return path;
    }
    /* Check for __fspath__ method */
    PyObject *func = PyObject_GetAttrString(path, "__fspath__");
    if (func) {
        PyObject *result = PyObject_CallNoArgs(func);
        Py_DECREF(func);
        return result;
    }
    PyErr_Clear();
    PyErr_Format(PyExc_TypeError,
                 "expected str, bytes or os.PathLike object, not %.200s",
                 Py_TYPE(path)->tp_name);
    return NULL;
}

/* Minimal _operator stub — _operator.o removed to save ~256K.
 * Pure Python fallback in operator.py handles all functionality.
 * Multi-phase (PEP 489), stateless: safe in subinterpreters. */
static PyMethodDef _operator_stub_methods[] = {{NULL, NULL, 0, NULL}};
static struct PyModuleDef _operator_stub_module = {
    PyModuleDef_HEAD_INIT, "_operator", NULL, 0, _operator_stub_methods,
    _basilisk_stateless_stub_slots, NULL, NULL, NULL
};
static PyObject* PyInit__operator(void) {
    return PyModuleDef_Init(&_operator_stub_module);
}

/* Minimal _collections stub — _collectionsmodule.o removed to save ~265K.
 * Pure Python fallback in collections/__init__.py handles deque, OrderedDict.
 * Multi-phase (PEP 489), stateless: safe in subinterpreters. */
static PyMethodDef _collections_stub_methods[] = {{NULL, NULL, 0, NULL}};
static struct PyModuleDef _collections_stub_module = {
    PyModuleDef_HEAD_INIT, "_collections", NULL, 0, _collections_stub_methods,
    _basilisk_stateless_stub_slots, NULL, NULL, NULL
};
static PyObject* PyInit__collections(void) {
    return PyModuleDef_Init(&_collections_stub_module);
}

/* Minimal _sre stub — sre.o removed to save ~334K.
 * Functionally empty by decision (see docs/SUBINTERPRETER_AUDIT.md §D3):
 * restoring real regex is a tracked follow-up pending evidence of need.
 * Multi-phase (PEP 489), stateless: importable (but inert) in
 * subinterpreters. */
static PyMethodDef _sre_stub_methods[] = {{NULL, NULL, 0, NULL}};
static struct PyModuleDef _sre_stub_module = {
    PyModuleDef_HEAD_INIT, "_sre", NULL, 0, _sre_stub_methods,
    _basilisk_stateless_stub_slots, NULL, NULL, NULL
};
static PyObject* PyInit__sre(void) {
    return PyModuleDef_Init(&_sre_stub_module);
}

/* Minimal _thread stub — _threadmodule.o removed to save ~252K.
 * IC is single-threaded. _thread MUST be in _inittab: importlib._bootstrap's
 * _setup() imports it with no fallback, in EVERY interpreter — including
 * subinterpreters, which makes this module a hard prerequisite for the
 * sandbox spawn primitive.
 *
 * Multi-phase (PEP 489) with a per-module HEAP lock type created via
 * PyType_FromSpec in the Py_mod_exec slot. The previous single-phase version
 * used a static PyTypeObject with a comment claiming PyType_FromSpec
 * "corrupts interpreter state during early init"; that observation dated
 * from main-interpreter bootstrap experiments with the OLD init sequence.
 * Under multi-phase init the exec slot runs via importlib after the type
 * machinery is fully ready (in both main and subinterpreters), which is the
 * standard, supported pattern — validated by the host-embedded test harness
 * (test_subinterpreter_harness.c). If a wasm-only corruption ever
 * reproduces, diagnose before reverting to a static type: a static type is
 * exactly the PEP 554 cross-interpreter leak this work removes. */

typedef struct {
    PyObject_HEAD
} _thread_lock_object;

typedef struct {
    PyObject *lock_type;
} _thread_state;

static PyObject* _lock_acquire(PyObject *self, PyObject *args, PyObject *kwargs) {
    Py_RETURN_TRUE;
}
static PyObject* _lock_release(PyObject *self, PyObject *args) {
    Py_RETURN_NONE;
}
static PyObject* _lock_enter(PyObject *self, PyObject *args) {
    Py_INCREF(self);
    return self;
}
static PyObject* _lock_exit(PyObject *self, PyObject *args) {
    Py_RETURN_FALSE;
}

static void _lock_dealloc(PyObject *self) {
    /* Heap-type instances own a strong reference to their type. */
    PyTypeObject *tp = Py_TYPE(self);
    tp->tp_free(self);
    Py_DECREF(tp);
}

static PyMethodDef _lock_methods[] = {
    {"acquire",     (PyCFunction)_lock_acquire, METH_VARARGS | METH_KEYWORDS, NULL},
    {"acquire_lock",(PyCFunction)_lock_acquire, METH_VARARGS | METH_KEYWORDS, NULL},
    {"release",     (PyCFunction)_lock_release, METH_VARARGS, NULL},
    {"release_lock",(PyCFunction)_lock_release, METH_VARARGS, NULL},
    {"locked",      (PyCFunction)_lock_exit,    METH_NOARGS, NULL},
    {"__enter__",   (PyCFunction)_lock_enter,   METH_NOARGS, NULL},
    {"__exit__",    (PyCFunction)_lock_exit,    METH_VARARGS, NULL},
    {NULL, NULL, 0, NULL}
};

static PyType_Slot _lock_type_slots[] = {
    {Py_tp_dealloc, _lock_dealloc},
    {Py_tp_methods, _lock_methods},
    {Py_tp_new, PyType_GenericNew},
    {0, NULL}
};

static PyType_Spec _lock_type_spec = {
    .name = "_thread.lock",
    .basicsize = sizeof(_thread_lock_object),
    .flags = Py_TPFLAGS_DEFAULT,
    .slots = _lock_type_slots,
};

static inline _thread_state* get_thread_state(PyObject *module) {
    void *state = PyModule_GetState(module);
    assert(state != NULL);
    return (_thread_state *)state;
}

static PyObject* _thread_allocate_lock(PyObject *self, PyObject *args) {
    PyObject *lock_type = get_thread_state(self)->lock_type;
    return PyObject_CallNoArgs(lock_type);
}
static PyObject* _thread_get_ident(PyObject *self, PyObject *args) {
    return PyLong_FromLong(1);
}
static PyObject* _thread_count(PyObject *self, PyObject *args) {
    return PyLong_FromLong(1);
}

static PyMethodDef _thread_stub_methods[] = {
    {"allocate_lock", _thread_allocate_lock, METH_NOARGS, NULL},
    {"allocate",      _thread_allocate_lock, METH_NOARGS, NULL},
    {"get_ident",     _thread_get_ident,     METH_NOARGS, NULL},
    {"_count",        _thread_count,         METH_NOARGS, NULL},
    {NULL, NULL, 0, NULL}
};

static int _thread_exec(PyObject *module) {
    _thread_state *state = get_thread_state(module);

    PyObject *lock_type = PyType_FromSpec(&_lock_type_spec);
    if (lock_type == NULL) {
        return -1;
    }
    state->lock_type = lock_type;

    Py_INCREF(lock_type);
    if (PyModule_AddObject(module, "LockType", lock_type) < 0) {
        Py_DECREF(lock_type);
        return -1;
    }
    Py_INCREF(lock_type);
    if (PyModule_AddObject(module, "RLock", lock_type) < 0) {
        Py_DECREF(lock_type);
        return -1;
    }
    if (PyModule_AddObject(module, "TIMEOUT_MAX", PyFloat_FromDouble(1e15)) < 0) {
        return -1;
    }
    return 0;
}

static int _thread_traverse(PyObject *module, visitproc visit, void *arg) {
    _thread_state *state = (_thread_state *)PyModule_GetState(module);
    if (state) {
        Py_VISIT(state->lock_type);
    }
    return 0;
}

static int _thread_clear(PyObject *module) {
    _thread_state *state = (_thread_state *)PyModule_GetState(module);
    if (state) {
        Py_CLEAR(state->lock_type);
    }
    return 0;
}

static void _thread_free(void *module) {
    _thread_clear((PyObject *)module);
}

static PyModuleDef_Slot _thread_stub_slots[] = {
    {Py_mod_exec, _thread_exec},
    {Py_mod_multiple_interpreters, Py_MOD_PER_INTERPRETER_GIL_SUPPORTED},
    {0, NULL}
};

static struct PyModuleDef _thread_stub_module = {
    PyModuleDef_HEAD_INIT, "_thread", NULL, sizeof(_thread_state),
    _thread_stub_methods, _thread_stub_slots,
    _thread_traverse, _thread_clear, _thread_free
};

static PyObject* PyInit__thread(void) {
    return PyModuleDef_Init(&_thread_stub_module);
}

/* NOTE: Non-essential modules removed for wasm size reduction.
 * See CPYTHON_MIGRATION_NOTES.md section 8 for details.
 * Removed: time, _tracemalloc, _locale, _contextvars, itertools,
 *          _symtable, _tokenize, _suggestions, _sysconfig
 */

/* JSON C accelerator — restored for fast serialization (DB operations) */
extern PyObject* PyInit__json(void);

/* Internal modules (always needed by interpreter core) */
extern PyObject* PyMarshal_Init(void);
extern PyObject* PyInit__imp(void);
extern PyObject* _PyWarnings_Init(void);

/* Subinterpreter sandbox primitive (basilisk_sandbox.c). Its create slot
 * refuses anywhere but the MAIN interpreter, and so does each of its
 * functions, so listing it in the (global) inittab does not expose it to
 * sandboxed code. */
extern PyObject* PyInit__basilisk_sandbox(void);

/* dynload_shlib.o removed — no shared library loading on WASI/IC */
const char *_PyImport_DynLoadFiletab[] = { NULL };

/* What each module gives a sandbox, and why a sandbox may have it.
 *
 * Every module below is multi-phase and declares per-interpreter GIL
 * support: each interpreter gets its own instance and its own state. A
 * sandbox can make a fresh instance of any of them with
 * _imp.create_builtin(), so a module whose functions must not work in a
 * sandbox has to refuse there itself; removing an attribute is not enough.
 * _imp._override_multi_interp_extensions_check() lets a sandbox switch off
 * check_multi_interp_extensions for itself; that opens no entry here, as
 * every one is multi-phase, but it lets a sandbox reload the core modules
 * sys and builtins (basilisk_sandbox.c keeps that harmless; see
 * remove_unaudited_sys_functions). _basilisk_ic and the Cedar module are
 * not in this table: the host creates them in the main interpreter's
 * sys.modules only, so no sandbox can create them.
 *
 *   posix        needed when any interpreter is created (importlib's
 *                bootstrap imports it); every function that reaches the
 *                canister's filesystem refuses outside the main
 *                interpreter (fspath alone touches nothing).
 *   _io          needed when any interpreter is created (sys streams,
 *                open()); StringIO and BytesIO work in memory. Opening a
 *                file or descriptor raises the "open" audit event, which
 *                basilisk_sandbox.c's audit hook refuses in a sandbox;
 *                spawn drops the streams CPython opened on fds 0-2.
 *   _abc _codecs _functools _string _struct _typing _json
 *                computation on the objects passed in; any state is the
 *                interpreter's own.
 *   _stat errno  constants and predicates on numbers.
 *   _collections _operator _sre _signal
 *                empty stubs.
 *   _thread      stub: no threads, locks that never block. importlib's
 *                bootstrap needs it in every interpreter.
 *   _weakref     weak references to the interpreter's own objects.
 *   atexit       callbacks of the interpreter itself, run at its teardown.
 *   gc           the interpreter's own collector; get_objects,
 *                get_referrers and get_referents (which can hand out
 *                objects still being built) are refused by the audit hook.
 *   marshal      conversion of the interpreter's own objects to bytes and
 *                back; importlib's bootstrap needs it. In a sandbox the
 *                audit hook allows loads only of the image's frozen
 *                modules, and refuses dumps and load.
 *   _imp         the import system's builtin and frozen-module loader. No
 *                dynamic loading on WASI (create_dynamic is absent).
 *                docs/SUBINTERPRETER_AUDIT.md (D10) lists what each of its
 *                functions and those of sys, gc, _thread and _weakref
 *                reach.
 *   _warnings    the interpreter's own warning filters.
 *   _basilisk_sandbox
 *                refuses to exist outside the main interpreter.
 */
struct _inittab _PyImport_Inittab[] = {
    /* Core modules for Py_Initialize */
    {"posix", PyInit_posix},
    {"_io", PyInit__io},
    {"_abc", PyInit__abc},
    {"_codecs", PyInit__codecs},
    {"_collections", PyInit__collections},  /* stub — _collectionsmodule.o removed */
    {"_functools", PyInit__functools},
    {"_operator", PyInit__operator},  /* stub — _operator.o removed */
    {"_sre", PyInit__sre},  /* stub — sre.o removed */
    {"_stat", PyInit__stat},
    {"_string", PyInit__string},
    {"_struct", PyInit__struct},
    {"_thread", PyInit__thread},  /* stub — _threadmodule.o removed; multi-phase, heap Lock/RLock type */
    {"_typing", PyInit__typing},
    {"_weakref", PyInit__weakref},
    {"atexit", PyInit_atexit},
    {"errno", PyInit_errno},
    {"gc", PyInit_gc},

    /* Modules needed during Py_Initialize */
    {"_signal", PyInit__signal},

    /* JSON C accelerator — restored for fast serialization */
    {"_json", PyInit__json},

    /* Sandbox spawn/teardown primitive — main interpreter ONLY (enforced
     * by the module's own create slot and by each of its functions) */
    {"_basilisk_sandbox", PyInit__basilisk_sandbox},

    /* Internal modules (always needed by interpreter core) */
    {"marshal", PyMarshal_Init},
    {"_imp", PyInit__imp},
    {"_warnings", _PyWarnings_Init},

    /* Sentinel */
    {0, 0}
};
