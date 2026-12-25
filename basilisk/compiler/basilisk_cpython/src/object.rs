//! Safe wrapper around CPython's PyObject*.
//!
//! PyObjectRef provides RAII-based reference counting and safe access
//! to CPython object operations.

use crate::ffi;
use core::ffi::c_char;
use core::fmt;
use core::ptr;

/// A reference-counted wrapper around a CPython `PyObject*`.
///
/// Automatically calls `Py_DecRef` on drop.
pub struct PyObjectRef {
    ptr: *mut ffi::PyObject,
}

// CPython objects are not Send/Sync in general, but on wasm32 (single-threaded) this is fine.
// The IC canister runtime is single-threaded.
unsafe impl Send for PyObjectRef {}
unsafe impl Sync for PyObjectRef {}

impl PyObjectRef {
    /// Create a new PyObjectRef from a raw pointer.
    ///
    /// # Safety
    /// The pointer must be a valid, non-null PyObject* with an owned reference
    /// (i.e., the caller has already incremented the refcount or is transferring ownership).
    pub unsafe fn from_owned(ptr: *mut ffi::PyObject) -> Option<Self> {
        if ptr.is_null() {
            None
        } else {
            Some(PyObjectRef { ptr })
        }
    }

    /// Create a PyObjectRef from a borrowed reference (increments refcount).
    ///
    /// # Safety
    /// The pointer must be a valid, non-null PyObject*.
    pub unsafe fn from_borrowed(ptr: *mut ffi::PyObject) -> Option<Self> {
        if ptr.is_null() {
            None
        } else {
            ffi::Py_IncRef(ptr);
            Some(PyObjectRef { ptr })
        }
    }

    /// Get the raw pointer (does not transfer ownership).
    pub fn as_ptr(&self) -> *mut ffi::PyObject {
        self.ptr
    }

    /// Consume self and return the raw pointer without decrementing refcount.
    pub fn into_ptr(self) -> *mut ffi::PyObject {
        let ptr = self.ptr;
        core::mem::forget(self);
        ptr
    }

    // === Attribute access ===

    /// Get an attribute by name. Equivalent to `getattr(obj, name)`.
    pub fn get_attr(&self, name: &str) -> Result<PyObjectRef, PyError> {
        let py_name = PyObjectRef::from_str(name)?;
        unsafe {
            let result = ffi::PyObject_GetAttr(self.ptr, py_name.ptr);
            if result.is_null() {
                Err(PyError::fetch())
            } else {
                Ok(PyObjectRef { ptr: result })
            }
        }
    }

    /// Set an attribute by name. Equivalent to `setattr(obj, name, value)`.
    pub fn set_attr(&self, name: &str, value: &PyObjectRef) -> Result<(), PyError> {
        let py_name = PyObjectRef::from_str(name)?;
        unsafe {
            let result = ffi::PyObject_SetAttr(self.ptr, py_name.ptr, value.ptr);
            if result < 0 {
                Err(PyError::fetch())
            } else {
                Ok(())
            }
        }
    }

    /// Check if object has an attribute.
    pub fn has_attr(&self, name: &str) -> bool {
        match PyObjectRef::from_str(name) {
            Ok(py_name) => unsafe { ffi::PyObject_HasAttr(self.ptr, py_name.ptr) != 0 },
            Err(_) => false,
        }
    }

    // === Call protocol ===

    /// Call this object with positional args (tuple) and optional kwargs (dict).
    pub fn call(
        &self,
        args: &PyObjectRef,
        kwargs: Option<&PyObjectRef>,
    ) -> Result<PyObjectRef, PyError> {
        unsafe {
            let kwargs_ptr = kwargs.map_or(ptr::null_mut(), |k| k.ptr);
            let result = ffi::PyObject_Call(self.ptr, args.ptr, kwargs_ptr);
            if result.is_null() {
                Err(PyError::fetch())
            } else {
                Ok(PyObjectRef { ptr: result })
            }
        }
    }

    /// Call this object with no arguments.
    pub fn call_no_args(&self) -> Result<PyObjectRef, PyError> {
        unsafe {
            let empty_tuple = ffi::PyTuple_New(0);
            let result = ffi::PyObject_CallObject(self.ptr, empty_tuple);
            ffi::Py_DecRef(empty_tuple);
            if result.is_null() {
                Err(PyError::fetch())
            } else {
                Ok(PyObjectRef { ptr: result })
            }
        }
    }

    // === Iterator / Generator protocol ===

    /// Get the next item from an iterator. Returns Ok(Some(item)) for a value,
    /// Ok(None) for StopIteration, and Err for other errors.
    pub fn iter_next(&self) -> Result<Option<PyObjectRef>, PyError> {
        unsafe {
            let result = ffi::PyIter_Next(self.ptr);
            if result.is_null() {
                if ffi::PyErr_Occurred().is_null() {
                    Ok(None) // StopIteration (no error set)
                } else {
                    Err(PyError::fetch())
                }
            } else {
                Ok(Some(PyObjectRef { ptr: result }))
            }
        }
    }

    /// Call a method on this object with one argument.
    /// Equivalent to `obj.method_name(arg)`.
    pub fn call_method_one_arg(
        &self,
        method_name: &str,
        arg: &PyObjectRef,
    ) -> Result<PyObjectRef, PyError> {
        let method = self.get_attr(method_name)?;
        let args_tuple = crate::PyTuple::new(vec![arg.clone()])?;
        method.call(&args_tuple.into_object(), None)
    }

    // === Item access (for dicts, sequences) ===

    /// Get an item by key. Equivalent to `obj[key]`.
    pub fn get_item(&self, key: &PyObjectRef) -> Result<PyObjectRef, PyError> {
        unsafe {
            let result = ffi::PyObject_GetItem(self.ptr, key.ptr);
            if result.is_null() {
                Err(PyError::fetch())
            } else {
                Ok(PyObjectRef { ptr: result })
            }
        }
    }

    /// Get an item by string key. Convenience for dict access.
    pub fn get_item_str(&self, key: &str) -> Result<PyObjectRef, PyError> {
        let py_key = PyObjectRef::from_str(key)?;
        self.get_item(&py_key)
    }

    /// Set an item by key. Equivalent to `obj[key] = value`.
    pub fn set_item(&self, key: &PyObjectRef, value: &PyObjectRef) -> Result<(), PyError> {
        unsafe {
            let result = ffi::PyObject_SetItem(self.ptr, key.ptr, value.ptr);
            if result < 0 {
                Err(PyError::fetch())
            } else {
                Ok(())
            }
        }
    }

    // === String conversion ===

    /// Convert to Python string representation. Equivalent to `str(obj)`.
    pub fn str_repr(&self) -> Result<String, PyError> {
        unsafe {
            let py_str = ffi::PyObject_Str(self.ptr);
            if py_str.is_null() {
                return Err(PyError::fetch());
            }
            let result = utf8_of(py_str).ok_or_else(PyError::fetch);
            ffi::Py_DecRef(py_str);
            result
        }
    }

    // === Type checking ===

    /// Get the type name of this object.
    pub fn type_name(&self) -> String {
        unsafe {
            let type_obj = ffi::PyObject_Type(self.ptr);
            if type_obj.is_null() {
                return "unknown".to_string();
            }
            let name_attr = ffi::PyObject_GetAttrString(type_obj, b"__name__\0".as_ptr() as *const c_char);
            let result = if name_attr.is_null() {
                ffi::PyErr_Clear();
                "unknown".to_string()
            } else {
                let s = utf8_of(name_attr).unwrap_or_else(|| {
                    ffi::PyErr_Clear();
                    "unknown".to_string()
                });
                ffi::Py_DecRef(name_attr);
                s
            };
            ffi::Py_DecRef(type_obj);
            result
        }
    }

    /// Check if the object is Python None.
    pub fn is_none(&self) -> bool {
        unsafe { self.ptr == &mut ffi::_Py_NoneStruct as *mut ffi::PyObject }
    }

    /// Check truthiness. Equivalent to `bool(obj)`.
    pub fn is_true(&self) -> bool {
        unsafe { ffi::PyObject_IsTrue(self.ptr) == 1 }
    }

    // === Factory methods ===

    /// Create Python None.
    pub fn none() -> PyObjectRef {
        unsafe {
            let ptr = &mut ffi::_Py_NoneStruct as *mut ffi::PyObject;
            ffi::Py_IncRef(ptr);
            PyObjectRef { ptr }
        }
    }

    /// Create a Python string from a Rust &str, NUL characters included.
    pub fn from_str(s: &str) -> Result<PyObjectRef, PyError> {
        unsafe {
            let ptr = ffi::PyUnicode_FromStringAndSize(
                s.as_ptr() as *const c_char,
                s.len() as ffi::Py_ssize_t,
            );
            if ptr.is_null() {
                Err(PyError::fetch())
            } else {
                Ok(PyObjectRef { ptr })
            }
        }
    }

    /// Create a Python int from i64.
    pub fn from_i64(v: i64) -> Result<PyObjectRef, PyError> {
        unsafe {
            let ptr = ffi::PyLong_FromLongLong(v as core::ffi::c_longlong);
            if ptr.is_null() {
                Err(PyError::fetch())
            } else {
                Ok(PyObjectRef { ptr })
            }
        }
    }

    /// Create a Python int from u64.
    pub fn from_u64(v: u64) -> Result<PyObjectRef, PyError> {
        unsafe {
            let ptr = ffi::PyLong_FromUnsignedLongLong(v as core::ffi::c_ulonglong);
            if ptr.is_null() {
                Err(PyError::fetch())
            } else {
                Ok(PyObjectRef { ptr })
            }
        }
    }

    /// Create a Python int from u128.
    pub fn from_u128(v: u128) -> Result<PyObjectRef, PyError> {
        match u64::try_from(v) {
            Ok(small) => PyObjectRef::from_u64(small),
            Err(_) => PyObjectRef::from_decimal(&v.to_string()),
        }
    }

    /// Create a Python int from i128.
    pub fn from_i128(v: i128) -> Result<PyObjectRef, PyError> {
        match i64::try_from(v) {
            Ok(small) => PyObjectRef::from_i64(small),
            Err(_) => PyObjectRef::from_decimal(&v.to_string()),
        }
    }

    /// Create a Python int from its decimal digits, with an optional
    /// leading '-'. CPython's limit on the number of digits applies, as it
    /// does to `int(text)`.
    pub fn from_decimal(digits: &str) -> Result<PyObjectRef, PyError> {
        let c_digits = CString::new(digits)?;
        unsafe {
            let ptr = ffi::PyLong_FromString(c_digits.as_ptr(), ptr::null_mut(), 10);
            PyObjectRef::from_owned(ptr).ok_or_else(PyError::fetch)
        }
    }

    /// Create a Python float from f64.
    pub fn from_f64(v: f64) -> Result<PyObjectRef, PyError> {
        unsafe {
            let ptr = ffi::PyFloat_FromDouble(v);
            if ptr.is_null() {
                Err(PyError::fetch())
            } else {
                Ok(PyObjectRef { ptr })
            }
        }
    }

    /// Create a Python bool.
    pub fn from_bool(v: bool) -> PyObjectRef {
        unsafe {
            let ptr = ffi::PyBool_FromLong(if v { 1 } else { 0 });
            // PyBool_FromLong never fails
            PyObjectRef { ptr }
        }
    }

    /// Create Python bytes from a byte slice.
    pub fn from_bytes(data: &[u8]) -> Result<PyObjectRef, PyError> {
        unsafe {
            let ptr = ffi::PyBytes_FromStringAndSize(
                data.as_ptr() as *const c_char,
                data.len() as ffi::Py_ssize_t,
            );
            if ptr.is_null() {
                Err(PyError::fetch())
            } else {
                Ok(PyObjectRef { ptr })
            }
        }
    }

    // === Extraction methods ===

    /// Extract as Rust String (from Python str), NUL characters included.
    pub fn extract_str(&self) -> Result<String, PyError> {
        unsafe { utf8_of(self.ptr).ok_or_else(PyError::fetch) }
    }

    /// Extract as i64 (from Python int).
    pub fn extract_i64(&self) -> Result<i64, PyError> {
        unsafe {
            let v = ffi::PyLong_AsLongLong(self.ptr);
            if v == -1 && !ffi::PyErr_Occurred().is_null() {
                Err(PyError::fetch())
            } else {
                Ok(v as i64)
            }
        }
    }

    /// Extract as u64 (from Python int).
    pub fn extract_u64(&self) -> Result<u64, PyError> {
        unsafe {
            let v = ffi::PyLong_AsUnsignedLongLong(self.ptr);
            if !ffi::PyErr_Occurred().is_null() {
                Err(PyError::fetch())
            } else {
                Ok(v as u64)
            }
        }
    }

    /// Extract as f64 (from Python float).
    pub fn extract_f64(&self) -> Result<f64, PyError> {
        unsafe {
            let v = ffi::PyFloat_AsDouble(self.ptr);
            if v == -1.0 && !ffi::PyErr_Occurred().is_null() {
                Err(PyError::fetch())
            } else {
                Ok(v)
            }
        }
    }

    /// Extract as bool. Equivalent to `bool(obj)`; an error in `__bool__` is
    /// returned, not read as False.
    pub fn extract_bool(&self) -> Result<bool, PyError> {
        match unsafe { ffi::PyObject_IsTrue(self.ptr) } {
            -1 => Err(PyError::fetch()),
            v => Ok(v == 1),
        }
    }

    /// Extract as u128 (from a Python int, or an object with `__index__`).
    pub fn extract_u128(&self) -> Result<u128, PyError> {
        let index = unsafe { PyObjectRef::from_owned(ffi::PyNumber_Index(self.ptr)) }
            .ok_or_else(PyError::fetch)?;
        let digits = index.str_repr()?;
        digits
            .parse()
            .map_err(|_| PyError::new("OverflowError", "int out of range for u128"))
    }

    /// Extract as byte vector (from Python bytes).
    pub fn extract_bytes(&self) -> Result<Vec<u8>, PyError> {
        unsafe {
            let mut buffer: *const c_char = ptr::null();
            let mut length: ffi::Py_ssize_t = 0;
            let result = ffi::PyBytes_AsStringAndSize(self.ptr, &mut buffer, &mut length);
            if result < 0 {
                Err(PyError::fetch())
            } else {
                let slice = core::slice::from_raw_parts(buffer as *const u8, length as usize);
                Ok(slice.to_vec())
            }
        }
    }
}

impl Clone for PyObjectRef {
    fn clone(&self) -> Self {
        unsafe {
            ffi::Py_IncRef(self.ptr);
        }
        PyObjectRef { ptr: self.ptr }
    }
}

impl Drop for PyObjectRef {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                ffi::Py_DecRef(self.ptr);
            }
        }
    }
}

impl fmt::Debug for PyObjectRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.str_repr() {
            Ok(s) => write!(f, "PyObject({})", s),
            Err(_) => write!(f, "PyObject(<repr failed>)"),
        }
    }
}

// === Error type ===

/// Python exception captured from CPython.
#[derive(Debug)]
pub struct PyError {
    pub type_name: String,
    pub message: String,
    /// For StopIteration exceptions, this holds the `.value` attribute
    /// which carries the generator's return value.
    pub value: Option<PyObjectRef>,
}

impl PyError {
    /// Fetch and clear the current Python exception.
    pub fn fetch() -> Self {
        unsafe {
            let mut ptype: *mut ffi::PyObject = ptr::null_mut();
            let mut pvalue: *mut ffi::PyObject = ptr::null_mut();
            let mut ptraceback: *mut ffi::PyObject = ptr::null_mut();

            ffi::PyErr_Fetch(&mut ptype, &mut pvalue, &mut ptraceback);
            ffi::PyErr_NormalizeException(&mut ptype, &mut pvalue, &mut ptraceback);

            let type_name = if !ptype.is_null() {
                let name_attr = ffi::PyObject_GetAttrString(
                    ptype,
                    b"__name__\0".as_ptr() as *const c_char,
                );
                let name = if !name_attr.is_null() {
                    let s = utf8_of(name_attr).unwrap_or_else(|| {
                        ffi::PyErr_Clear();
                        "UnknownError".to_string()
                    });
                    ffi::Py_DecRef(name_attr);
                    s
                } else {
                    ffi::PyErr_Clear();
                    "UnknownError".to_string()
                };
                ffi::Py_DecRef(ptype);
                name
            } else {
                "UnknownError".to_string()
            };

            let (message, value) = if !pvalue.is_null() {
                // For StopIteration, extract .value (the generator return value)
                let stop_iter_value = if type_name == "StopIteration" {
                    let val_attr = ffi::PyObject_GetAttrString(
                        pvalue,
                        b"value\0".as_ptr() as *const c_char,
                    );
                    if !val_attr.is_null() {
                        // val_attr is an owned ref from GetAttrString
                        Some(PyObjectRef { ptr: val_attr })
                    } else {
                        ffi::PyErr_Clear();
                        None
                    }
                } else {
                    None
                };

                let str_obj = ffi::PyObject_Str(pvalue);
                let msg = if !str_obj.is_null() {
                    let s = utf8_of(str_obj).unwrap_or_else(|| {
                        ffi::PyErr_Clear();
                        String::new()
                    });
                    ffi::Py_DecRef(str_obj);
                    s
                } else {
                    ffi::PyErr_Clear();
                    String::new()
                };
                ffi::Py_DecRef(pvalue);
                (msg, stop_iter_value)
            } else {
                (String::new(), None)
            };

            if !ptraceback.is_null() {
                ffi::Py_DecRef(ptraceback);
            }

            PyError { type_name, message, value }
        }
    }

    /// Create an error without fetching from Python.
    pub fn new(type_name: &str, message: &str) -> Self {
        PyError {
            type_name: type_name.to_string(),
            message: message.to_string(),
            value: None,
        }
    }

    /// Raise this error in Python: as the builtin exception of the same
    /// name, or, for one that takes more than a message (such as
    /// UnicodeEncodeError), as ValueError when it is one, else RuntimeError.
    /// Returns the NULL that a C function returns to signal it.
    pub fn raise(&self) -> *mut ffi::PyObject {
        unsafe {
            let message = match PyObjectRef::from_str(&self.message) {
                Ok(m) => m,
                Err(_) => return ptr::null_mut(),
            };
            let class = builtin_exception(&self.type_name).unwrap_or(ffi::PyExc_RuntimeError);
            let built = PyObjectRef::from_borrowed(class)
                .and_then(|c| crate::PyTuple::new(vec![message.clone()]).ok().map(|args| (c, args)))
                .and_then(|(c, args)| c.call(&args.into_object(), None).ok());
            match built {
                Some(exception) => ffi::PyErr_SetObject(class, exception.as_ptr()),
                None => {
                    let fallback = if ffi::PyObject_IsSubclass(class, ffi::PyExc_ValueError) == 1 {
                        ffi::PyExc_ValueError
                    } else {
                        ffi::PyExc_RuntimeError
                    };
                    ffi::PyErr_Clear();
                    ffi::PyErr_SetObject(fallback, message.as_ptr());
                }
            }
            ptr::null_mut()
        }
    }

    /// Format as "TypeName: message".
    pub fn to_rust_err_string(&self) -> String {
        if self.message.is_empty() {
            self.type_name.clone()
        } else {
            format!("{}: {}", self.type_name, self.message)
        }
    }
}

impl fmt::Display for PyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_rust_err_string())
    }
}

/// The builtin exception class called `name`, if there is one.
unsafe fn builtin_exception(name: &str) -> Option<*mut ffi::PyObject> {
    let builtins = PyObjectRef::from_owned(ffi::PyImport_ImportModule(b"builtins\0".as_ptr() as *const c_char))?;
    let class = match builtins.get_attr(name) {
        Ok(class) => class,
        Err(_) => return None,
    };
    match ffi::PyObject_IsSubclass(class.as_ptr(), ffi::PyExc_BaseException) {
        1 => Some(class.as_ptr()), // builtins keeps it alive
        -1 => {
            ffi::PyErr_Clear();
            None
        }
        _ => None,
    }
}

// === Helpers: text across the C boundary ===

/// A NUL-terminated copy of a Rust string, for the C functions that take
/// `const char*`. Text with a NUL character inside is refused: such a
/// function would read only the part before it.
pub(crate) struct CString {
    data: Vec<u8>,
}

impl CString {
    pub(crate) fn new(s: &str) -> Result<Self, PyError> {
        if s.as_bytes().contains(&0) {
            return Err(PyError::new("ValueError", "embedded null character"));
        }
        let mut data = Vec::with_capacity(s.len() + 1);
        data.extend_from_slice(s.as_bytes());
        data.push(0);
        Ok(CString { data })
    }

    pub(crate) fn as_ptr(&self) -> *const c_char {
        self.data.as_ptr() as *const c_char
    }
}

/// The UTF-8 text of a Python str, with its full length.
///
/// Returns None with a Python exception set when `obj` is not a str or
/// cannot be encoded (a lone surrogate).
pub(crate) unsafe fn utf8_of(obj: *mut ffi::PyObject) -> Option<String> {
    let mut size: ffi::Py_ssize_t = 0;
    let data = ffi::PyUnicode_AsUTF8AndSize(obj, &mut size);
    if data.is_null() {
        return None;
    }
    let bytes = core::slice::from_raw_parts(data as *const u8, size as usize);
    match core::str::from_utf8(bytes) {
        Ok(text) => Some(text.to_string()),
        Err(_) => {
            // CPython encodes strictly, so this does not happen; if it ever
            // did, say so rather than hand back altered text.
            ffi::PyErr_SetString(
                ffi::PyExc_ValueError,
                b"str is not valid UTF-8\0".as_ptr() as *const c_char,
            );
            None
        }
    }
}
