//! IC API bindings exposed as the _basilisk_ic CPython module.
//!
//! Each function is a CPython C-API method (PyCFunction) that wraps an IC system call.
//! These are identical for every canister.

use basilisk_cpython::ffi;
use basilisk_cpython::PyObjectRef;
use slotmap::Key as _SlotMapKey;

/// Create the _basilisk_ic Python module with all IC API bindings.
pub fn basilisk_ic_create_module() -> Result<PyObjectRef, basilisk_cpython::PyError> {
    // Method table for the _basilisk_ic module.
    // Must hold every add_method! below plus one null sentinel; grow it when
    // adding a method (an off-by-one here traps canister_init with a bounds panic).
    static mut METHODS: [ffi::PyMethodDef; 79] = unsafe { core::mem::zeroed() };

    unsafe {
        let methods = &mut METHODS;
        let mut i = 0;

        macro_rules! add_method {
            ($name:expr, $func:ident, $flags:expr) => {
                methods[i] = ffi::PyMethodDef {
                    ml_name: concat!($name, "\0").as_ptr() as *const core::ffi::c_char,
                    ml_meth: Some($func),
                    ml_flags: $flags,
                    ml_doc: core::ptr::null(),
                };
                i += 1;
            };
        }

        add_method!("accept_message", ic_accept_message, ffi::METH_NOARGS);
        add_method!("arg_data_raw", ic_arg_data_raw, ffi::METH_NOARGS);
        add_method!("arg_data_raw_size", ic_arg_data_raw_size, ffi::METH_NOARGS);
        add_method!("caller", ic_caller, ffi::METH_NOARGS);
        add_method!("canister_balance", ic_canister_balance, ffi::METH_NOARGS);
        add_method!("canister_balance128", ic_canister_balance128, ffi::METH_NOARGS);
        add_method!("data_certificate", ic_data_certificate, ffi::METH_NOARGS);
        add_method!("id", ic_id, ffi::METH_NOARGS);
        add_method!("method_name", ic_method_name, ffi::METH_NOARGS);
        add_method!("msg_cycles_available", ic_msg_cycles_available, ffi::METH_NOARGS);
        add_method!("msg_cycles_available128", ic_msg_cycles_available128, ffi::METH_NOARGS);
        add_method!("msg_cycles_refunded", ic_msg_cycles_refunded, ffi::METH_NOARGS);
        add_method!("msg_cycles_refunded128", ic_msg_cycles_refunded128, ffi::METH_NOARGS);
        add_method!("reject_code", ic_reject_code, ffi::METH_NOARGS);
        add_method!("reject_message", ic_reject_message, ffi::METH_NOARGS);
        add_method!("stable_bytes", ic_stable_bytes, ffi::METH_NOARGS);
        add_method!("stable_size", ic_stable_size, ffi::METH_NOARGS);
        add_method!("stable64_size", ic_stable64_size, ffi::METH_NOARGS);
        add_method!("time", ic_time, ffi::METH_NOARGS);
        add_method!("candid_decode", ic_candid_decode, ffi::METH_O);
        add_method!("candid_encode", ic_candid_encode, ffi::METH_O);
        add_method!("msg_cycles_accept", ic_msg_cycles_accept, ffi::METH_O);
        add_method!("msg_cycles_accept128", ic_msg_cycles_accept128, ffi::METH_O);
        add_method!("performance_counter", ic_performance_counter, ffi::METH_O);
        add_method!("random_bytes", ic_random_bytes, ffi::METH_O);
        add_method!("print", ic_print, ffi::METH_O);
        add_method!("reject", ic_reject, ffi::METH_O);
        add_method!("reply_raw", ic_reply_raw, ffi::METH_O);
        add_method!("set_certified_data", ic_set_certified_data, ffi::METH_O);
        add_method!("trap", ic_trap, ffi::METH_O);
        add_method!("reply", ic_reply, ffi::METH_O);
        add_method!("stable_grow", ic_stable_grow, ffi::METH_O);
        add_method!("stable_read", ic_stable_read, ffi::METH_VARARGS);
        add_method!("stable_write", ic_stable_write, ffi::METH_VARARGS);
        add_method!("stable64_grow", ic_stable64_grow, ffi::METH_O);
        add_method!("stable64_read", ic_stable64_read, ffi::METH_VARARGS);
        add_method!("stable64_write", ic_stable64_write, ffi::METH_VARARGS);
        add_method!("set_timer", ic_set_timer, ffi::METH_VARARGS);
        add_method!("set_timer_interval", ic_set_timer_interval, ffi::METH_VARARGS);
        add_method!("clear_timer", ic_clear_timer, ffi::METH_O);
        add_method!("call_raw", ic_call_raw, ffi::METH_VARARGS);
        add_method!("call_raw128", ic_call_raw128, ffi::METH_VARARGS);
        add_method!("notify_raw", ic_notify_raw, ffi::METH_VARARGS);
        add_method!("notify_service_call", ic_notify_service_call, ffi::METH_O);
        add_method!("is_controller", ic_is_controller, ffi::METH_O);

        // Stable structures
        add_method!("smap_init", ic_smap_init, ffi::METH_O);
        add_method!("smap_insert", ic_smap_insert, ffi::METH_VARARGS);
        add_method!("smap_get", ic_smap_get, ffi::METH_VARARGS);
        add_method!("smap_remove", ic_smap_remove, ffi::METH_VARARGS);
        add_method!("smap_contains_key", ic_smap_contains_key, ffi::METH_VARARGS);
        add_method!("smap_len", ic_smap_len, ffi::METH_O);
        add_method!("smap_keys", ic_smap_keys, ffi::METH_O);
        add_method!("smap_items", ic_smap_items, ffi::METH_O);
        add_method!("smap_range", ic_smap_range, ffi::METH_VARARGS);
        add_method!("sset_init", ic_sset_init, ffi::METH_O);
        add_method!("sset_insert", ic_sset_insert, ffi::METH_VARARGS);
        add_method!("sset_remove", ic_sset_remove, ffi::METH_VARARGS);
        add_method!("sset_contains", ic_sset_contains, ffi::METH_VARARGS);
        add_method!("sset_len", ic_sset_len, ffi::METH_O);
        add_method!("sset_items", ic_sset_items, ffi::METH_O);
        add_method!("svec_init", ic_svec_init, ffi::METH_O);
        add_method!("svec_get", ic_svec_get, ffi::METH_VARARGS);
        add_method!("svec_push", ic_svec_push, ffi::METH_VARARGS);
        add_method!("svec_pop", ic_svec_pop, ffi::METH_O);
        add_method!("svec_set", ic_svec_set, ffi::METH_VARARGS);
        add_method!("svec_len", ic_svec_len, ffi::METH_O);
        add_method!("slog_init", ic_slog_init, ffi::METH_VARARGS);
        add_method!("slog_append", ic_slog_append, ffi::METH_VARARGS);
        add_method!("slog_get", ic_slog_get, ffi::METH_VARARGS);
        add_method!("slog_len", ic_slog_len, ffi::METH_O);
        add_method!("scell_init", ic_scell_init, ffi::METH_VARARGS);
        add_method!("scell_get", ic_scell_get, ffi::METH_O);
        add_method!("scell_set", ic_scell_set, ffi::METH_VARARGS);
        add_method!("sheap_init", ic_sheap_init, ffi::METH_O);
        add_method!("sheap_push", ic_sheap_push, ffi::METH_VARARGS);
        add_method!("sheap_pop", ic_sheap_pop, ffi::METH_O);
        add_method!("sheap_peek", ic_sheap_peek, ffi::METH_O);
        add_method!("sheap_len", ic_sheap_len, ffi::METH_O);

        // Sentinel (null terminator)
        assert!(
            i < methods.len(),
            "_basilisk_ic METHODS table too small: grow the array in ic_api.rs"
        );
        methods[i] = core::mem::zeroed();

        // Create module
        static mut MODULE_DEF: ffi::PyModuleDef = unsafe { core::mem::zeroed() };
        MODULE_DEF.m_base = ffi::PyModuleDef_HEAD_INIT;
        MODULE_DEF.m_name = b"_basilisk_ic\0".as_ptr() as *const core::ffi::c_char;
        MODULE_DEF.m_doc = core::ptr::null();
        MODULE_DEF.m_size = -1;
        MODULE_DEF.m_methods = METHODS.as_mut_ptr();

        let module = ffi::PyModule_Create(&mut MODULE_DEF as *mut ffi::PyModuleDef);
        if module.is_null() {
            return Err(basilisk_cpython::PyError::new(
                "SystemError",
                "Failed to create _basilisk_ic module",
            ));
        }

        // Register in sys.modules via Python code
        let sys_import = ffi::PyImport_ImportModule(
            b"sys\0".as_ptr() as *const core::ffi::c_char,
        );
        if !sys_import.is_null() {
            let modules = ffi::PyObject_GetAttrString(
                sys_import,
                b"modules\0".as_ptr() as *const core::ffi::c_char,
            );
            if !modules.is_null() {
                ffi::PyDict_SetItemString(
                    modules,
                    b"_basilisk_ic\0".as_ptr() as *const core::ffi::c_char,
                    module,
                );
                ffi::Py_DecRef(modules);
            }
            ffi::Py_DecRef(sys_import);
        }

        PyObjectRef::from_owned(module)
            .ok_or_else(|| basilisk_cpython::PyError::new("SystemError", "null module"))
    }
}

// ─── IC API C functions ─────────────────────────────────────────────────────

unsafe extern "C" fn ic_accept_message(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    ic_cdk::api::call::accept_message();
    PyObjectRef::none().into_ptr()
}

unsafe extern "C" fn ic_arg_data_raw(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let data = ic_cdk::api::call::arg_data_raw();
    match PyObjectRef::from_bytes(&data) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_arg_data_raw_size(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let size = ic_cdk::api::call::arg_data_raw_size();
    match PyObjectRef::from_u64(size as u64) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_caller(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let principal = ic_cdk::api::caller();
    let text = principal.to_text();
    let principal_class = match crate::PRINCIPAL_CLASS_OPTION.as_ref() {
        Some(c) => c,
        None => {
            // Fallback: return as string
            match PyObjectRef::from_str(&text) {
                Ok(obj) => return obj.into_ptr(),
                Err(_) => return core::ptr::null_mut(),
            }
        }
    };
    let from_str = match principal_class.get_attr("from_str") {
        Ok(f) => f,
        Err(_) => return core::ptr::null_mut(),
    };
    let text_obj = match PyObjectRef::from_str(&text) {
        Ok(o) => o,
        Err(_) => return core::ptr::null_mut(),
    };
    let args = match basilisk_cpython::PyTuple::new(vec![text_obj]) {
        Ok(a) => a,
        Err(_) => return core::ptr::null_mut(),
    };
    match from_str.call(&args.into_object(), None) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_canister_balance(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    match PyObjectRef::from_u64(ic_cdk::api::canister_balance() as u64) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_canister_balance128(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    match PyObjectRef::from_u128(ic_cdk::api::canister_balance128()) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_data_certificate(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    match ic_cdk::api::data_certificate() {
        Some(cert) => match PyObjectRef::from_bytes(&cert) {
            Ok(obj) => obj.into_ptr(),
            Err(_) => core::ptr::null_mut(),
        },
        None => PyObjectRef::none().into_ptr(),
    }
}

unsafe extern "C" fn ic_id(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let principal = ic_cdk::api::id();
    let text = principal.to_text();
    let principal_class = match crate::PRINCIPAL_CLASS_OPTION.as_ref() {
        Some(c) => c,
        None => match PyObjectRef::from_str(&text) {
            Ok(obj) => return obj.into_ptr(),
            Err(_) => return core::ptr::null_mut(),
        },
    };
    let from_str = match principal_class.get_attr("from_str") {
        Ok(f) => f,
        Err(_) => return core::ptr::null_mut(),
    };
    let text_obj = match PyObjectRef::from_str(&text) {
        Ok(o) => o,
        Err(_) => return core::ptr::null_mut(),
    };
    let args = match basilisk_cpython::PyTuple::new(vec![text_obj]) {
        Ok(a) => a,
        Err(_) => return core::ptr::null_mut(),
    };
    match from_str.call(&args.into_object(), None) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_method_name(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    match PyObjectRef::from_str(&ic_cdk::api::call::method_name()) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_msg_cycles_available(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    match PyObjectRef::from_u64(ic_cdk::api::call::msg_cycles_available() as u64) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_msg_cycles_available128(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    match PyObjectRef::from_u128(ic_cdk::api::call::msg_cycles_available128()) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_msg_cycles_refunded(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    match PyObjectRef::from_u64(ic_cdk::api::call::msg_cycles_refunded() as u64) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_msg_cycles_refunded128(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    match PyObjectRef::from_u128(ic_cdk::api::call::msg_cycles_refunded128()) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_reject_code(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let code = ic_cdk::api::call::reject_code();
    let attribute = match code {
        ic_cdk::api::call::RejectionCode::NoError => "NoError",
        ic_cdk::api::call::RejectionCode::SysFatal => "SysFatal",
        ic_cdk::api::call::RejectionCode::SysTransient => "SysTransient",
        ic_cdk::api::call::RejectionCode::DestinationInvalid => "DestinationInvalid",
        ic_cdk::api::call::RejectionCode::CanisterReject => "CanisterReject",
        ic_cdk::api::call::RejectionCode::CanisterError => "CanisterError",
        ic_cdk::api::call::RejectionCode::Unknown => "Unknown",
    };
    match basilisk_cpython::PyDict::new() {
        Ok(dict) => {
            let none = PyObjectRef::none();
            let _ = dict.set_item_str(attribute, &none);
            dict.into_object().into_ptr()
        }
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_reject_message(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    match PyObjectRef::from_str(&ic_cdk::api::call::reject_message()) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_stable_bytes(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    ic_cdk::trap(
        "ic.stable_bytes() is not available: the MemoryManager owns stable memory. \
         Use StableBTreeMap/StableVec/etc. for persistent storage, or ic.stable_read(offset, length) \
         for raw access to specific regions."
    );
}

unsafe extern "C" fn ic_stable_size(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    match PyObjectRef::from_u64(ic_cdk::api::stable::stable_size() as u64) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_stable64_size(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    match PyObjectRef::from_u64(ic_cdk::api::stable::stable64_size()) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_time(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    match PyObjectRef::from_u64(ic_cdk::api::time()) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_candid_decode(
    _self: *mut ffi::PyObject,
    arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let obj = match PyObjectRef::from_borrowed(arg) {
        Some(o) => o,
        None => return core::ptr::null_mut(),
    };
    let bytes: Vec<u8> = match obj.extract_bytes() {
        Ok(b) => b,
        Err(e) => return raise_argument_error("candid_decode: expected bytes argument", e),
    };
    match crate::candid_limits::decode(&bytes) {
        Ok(args) => {
            let s = format!("{}", args);
            match PyObjectRef::from_str(&s) {
                Ok(obj) => obj.into_ptr(),
                Err(_) => core::ptr::null_mut(),
            }
        }
        Err(e) => raise_value_error(&format!("candid_decode error: {}", e)),
    }
}

/// Read an unsigned LEB128 value from `bytes` starting at `*pos`, advancing `*pos`.
fn read_leb128(bytes: &[u8], pos: &mut usize) -> u64 {
    let mut result: u64 = 0;
    let mut shift = 0;
    loop {
        if *pos >= bytes.len() { break; }
        let byte = bytes[*pos];
        *pos += 1;
        result |= ((byte & 0x7f) as u64) << shift;
        if byte & 0x80 == 0 { break; }
        shift += 7;
    }
    result
}

/// Read a signed LEB128 (SLEB128) value from `bytes` starting at `*pos`, advancing `*pos`.
fn read_sleb128(bytes: &[u8], pos: &mut usize) -> i64 {
    let mut result: i64 = 0;
    let mut shift = 0;
    loop {
        if *pos >= bytes.len() { break; }
        let byte = bytes[*pos];
        *pos += 1;
        result |= ((byte & 0x7f) as i64) << shift;
        shift += 7;
        if byte & 0x80 == 0 {
            if shift < 64 && (byte & 0x40) != 0 {
                result |= !0i64 << shift;
            }
            break;
        }
    }
    result
}

/// Patch Candid binary: add `query` annotation (0x01) to any func types in the
/// type table that have zero annotations.  This is needed because
/// `IDLValue::Func` / `parse_idl_args` produce func types without annotations,
/// but the IC management canister expects `func query` for HTTP transforms.
fn patch_candid_func_query(mut bytes: Vec<u8>) -> Vec<u8> {
    if bytes.len() < 5 || &bytes[0..4] != b"DIDL" {
        return bytes;
    }
    let mut pos = 4;
    let type_count = read_leb128(&bytes, &mut pos);

    // Positions where annotation_count == 0 for func types
    let mut func_ann_positions: Vec<usize> = Vec::new();

    for _ in 0..type_count {
        if pos >= bytes.len() { return bytes; }
        let opcode = read_sleb128(&bytes, &mut pos);
        match opcode {
            -18 | -19 => {
                // opt / vec: one type index follows
                read_sleb128(&bytes, &mut pos);
            }
            -20 | -21 => {
                // record / variant: field_count × (hash + type)
                let field_count = read_leb128(&bytes, &mut pos);
                for _ in 0..field_count {
                    read_leb128(&bytes, &mut pos);  // field hash
                    read_sleb128(&bytes, &mut pos);  // field type
                }
            }
            -22 => {
                // func: arg types, ret types, annotations
                let arg_count = read_leb128(&bytes, &mut pos);
                for _ in 0..arg_count { read_sleb128(&bytes, &mut pos); }
                let ret_count = read_leb128(&bytes, &mut pos);
                for _ in 0..ret_count { read_sleb128(&bytes, &mut pos); }
                let ann_pos = pos;
                let ann_count = read_leb128(&bytes, &mut pos);
                for _ in 0..ann_count { pos += 1; }
                if ann_count == 0 {
                    func_ann_positions.push(ann_pos);
                }
            }
            -23 => {
                // service: method_count × (name_len + name + type)
                let method_count = read_leb128(&bytes, &mut pos);
                for _ in 0..method_count {
                    let name_len = read_leb128(&bytes, &mut pos);
                    pos += name_len as usize;
                    read_sleb128(&bytes, &mut pos);
                }
            }
            _ => {
                // Unknown compound type — bail out, return unmodified
                return bytes;
            }
        }
    }

    // Patch in reverse order so earlier positions stay valid
    for &ann_pos in func_ann_positions.iter().rev() {
        // Change annotation count from 0 to 1 and insert query annotation byte
        bytes[ann_pos] = 0x01; // annotation count = 1
        bytes.insert(ann_pos + 1, 0x01); // query annotation value
    }

    bytes
}

unsafe extern "C" fn ic_candid_encode(
    _self: *mut ffi::PyObject,
    arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let obj = match PyObjectRef::from_borrowed(arg) {
        Some(o) => o,
        None => return core::ptr::null_mut(),
    };
    let s: String = match obj.extract_str() {
        Ok(s) => s,
        Err(e) => return raise_argument_error("candid_encode: expected string argument", e),
    };
    match candid_parser::parse_idl_args(&s) {
        Ok(args) => {
            let bytes = match args.to_bytes() {
                Ok(b) => b,
                Err(e) => return raise_value_error(&format!("candid_encode error: {}", e)),
            };
            // Patch func types to include query annotation for IC HTTP transforms
            let bytes = patch_candid_func_query(bytes);
            match PyObjectRef::from_bytes(&bytes) {
                Ok(obj) => obj.into_ptr(),
                Err(_) => core::ptr::null_mut(),
            }
        }
        Err(e) => raise_value_error(&format!("candid_encode error: {}", e)),
    }
}

/// Raise ValueError(message) and return the NULL that signals it.
///
/// The message may quote text back, NUL characters included, so it goes in
/// as a sized str rather than a C string.
unsafe fn raise_value_error(message: &str) -> *mut ffi::PyObject {
    if let Ok(msg) = PyObjectRef::from_str(message) {
        ffi::PyErr_SetObject(ffi::PyExc_ValueError, msg.as_ptr());
    }
    core::ptr::null_mut()
}

/// Narrow an extracted int; OverflowError when it does not fit.
fn fits<T: TryFrom<u64>>(value: u64, what: &str) -> Result<T, basilisk_cpython::PyError> {
    T::try_from(value).map_err(|_| basilisk_cpython::PyError::new("OverflowError", &format!("{} out of range: {}", what, value)))
}

/// Raise TypeError(message) and return the NULL that signals it.
fn raise_type_error(message: &str) -> *mut ffi::PyObject {
    basilisk_cpython::PyError::new("TypeError", message).raise()
}

/// Raise the error that reading an argument gave, as the same exception,
/// with what was expected in front.
fn raise_argument_error(expected: &str, e: basilisk_cpython::PyError) -> *mut ffi::PyObject {
    basilisk_cpython::PyError::new(&e.type_name, &format!("{}: {}", expected, e.message)).raise()
}

unsafe extern "C" fn ic_msg_cycles_accept(
    _self: *mut ffi::PyObject,
    arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let obj = match PyObjectRef::from_borrowed(arg) {
        Some(o) => o,
        None => return core::ptr::null_mut(),
    };
    let max_amount: u64 = match obj.extract_u64() {
        Ok(v) => v,
        Err(e) => return raise_argument_error("msg_cycles_accept: expected int argument", e),
    };
    let accepted = ic_cdk::api::call::msg_cycles_accept(max_amount);
    match PyObjectRef::from_u64(accepted as u64) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_msg_cycles_accept128(
    _self: *mut ffi::PyObject,
    arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let obj = match PyObjectRef::from_borrowed(arg) {
        Some(o) => o,
        None => return core::ptr::null_mut(),
    };
    let max_amount: u128 = match obj.extract_u128() {
        Ok(v) => v,
        Err(e) => return raise_argument_error("msg_cycles_accept128: expected a non-negative int argument", e),
    };
    let accepted = ic_cdk::api::call::msg_cycles_accept128(max_amount);
    match PyObjectRef::from_u128(accepted) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

unsafe extern "C" fn ic_performance_counter(
    _self: *mut ffi::PyObject,
    arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let obj = match PyObjectRef::from_borrowed(arg) {
        Some(o) => o,
        None => return core::ptr::null_mut(),
    };
    let counter_type: u32 = match obj.extract_u64() {
        Ok(v) => match fits(v, "performance_counter: counter_type") { Ok(x) => x, Err(e) => return e.raise() },
        Err(e) => return raise_argument_error("performance_counter: expected int argument", e),
    };
    let count = ic_cdk::api::performance_counter(counter_type);
    match PyObjectRef::from_u64(count) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

/// The most random bytes one call gives: filling more would take a large
/// part of a message's instructions.
const MAX_RANDOM_BYTES: usize = 64 * 1024 * 1024;

/// ic.random_bytes(n) -> bytes from the canister's cryptographic random
/// generator, seeded with raw_rand just after init and post_upgrade; it
/// raises RuntimeError until then. os.urandom, secrets and uuid4 draw here.
unsafe extern "C" fn ic_random_bytes(
    _self: *mut ffi::PyObject,
    arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let obj = match PyObjectRef::from_borrowed(arg) {
        Some(o) => o,
        None => return core::ptr::null_mut(),
    };
    let n: usize = match obj.extract_u64() {
        Ok(v) => match fits(v, "random_bytes: n") { Ok(n) => n, Err(e) => return e.raise() },
        Err(e) => return raise_argument_error("random_bytes: n must be a non-negative int", e),
    };
    if !crate::python_init::randomness_seeded() {
        return basilisk_cpython::PyError::new(
            "RuntimeError",
            "random bytes are not available yet: the canister's random generator is seeded from raw_rand just \
             after init and post_upgrade, so it cannot be used in them or in the first messages after",
        )
        .raise();
    }
    if n > MAX_RANDOM_BYTES {
        return basilisk_cpython::PyError::new(
            "ValueError",
            &format!("random_bytes: at most {} bytes at a time", MAX_RANDOM_BYTES),
        )
        .raise();
    }
    // CPython allocates the bytes, raising MemoryError when it cannot, and
    // the generator fills them in place.
    let bytes = ffi::PyBytes_FromStringAndSize(core::ptr::null(), n as ffi::Py_ssize_t);
    if bytes.is_null() {
        return core::ptr::null_mut();
    }
    ic_wasi_polyfill::__ic_custom_random_get(ffi::PyBytes_AsString(bytes) as *mut u8, n);
    bytes
}

unsafe extern "C" fn ic_print(
    _self: *mut ffi::PyObject,
    arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let obj = match PyObjectRef::from_borrowed(arg) {
        Some(o) => o,
        None => return core::ptr::null_mut(),
    };
    let s: String = match obj.extract_str() {
        Ok(s) => s,
        Err(_) => match obj.str_repr() {
            Ok(s) => s,
            Err(_) => "<unprintable>".to_string(),
        },
    };
    ic_cdk::println!("{}", s);
    PyObjectRef::none().into_ptr()
}

unsafe extern "C" fn ic_reject(
    _self: *mut ffi::PyObject,
    arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let obj = match PyObjectRef::from_borrowed(arg) {
        Some(o) => o,
        None => return core::ptr::null_mut(),
    };
    let message: String = match obj.extract_str() {
        Ok(s) => s,
        Err(e) => return raise_argument_error("reject: expected string argument", e),
    };
    ic_cdk::api::call::reject(&message);
    PyObjectRef::none().into_ptr()
}

unsafe extern "C" fn ic_reply_raw(
    _self: *mut ffi::PyObject,
    arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let obj = match PyObjectRef::from_borrowed(arg) {
        Some(o) => o,
        None => return core::ptr::null_mut(),
    };
    let bytes: Vec<u8> = match obj.extract_bytes() {
        Ok(b) => b,
        Err(e) => return raise_argument_error("reply_raw: expected bytes argument", e),
    };
    ic_cdk::api::call::reply_raw(&bytes);
    PyObjectRef::none().into_ptr()
}

unsafe extern "C" fn ic_set_certified_data(
    _self: *mut ffi::PyObject,
    arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let obj = match PyObjectRef::from_borrowed(arg) {
        Some(o) => o,
        None => return core::ptr::null_mut(),
    };
    let data: Vec<u8> = match obj.extract_bytes() {
        Ok(b) => b,
        Err(e) => return raise_argument_error("set_certified_data: expected bytes argument", e),
    };
    ic_cdk::api::set_certified_data(&data);
    PyObjectRef::none().into_ptr()
}

unsafe extern "C" fn ic_trap(
    _self: *mut ffi::PyObject,
    arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let obj = match PyObjectRef::from_borrowed(arg) {
        Some(o) => o,
        None => { ic_cdk::trap("trap: invalid argument"); }
    };
    let message: String = match obj.extract_str() {
        Ok(s) => s,
        Err(_) => "trap called with non-string argument".to_string(),
    };
    ic_cdk::trap(&message);
}

/// ic.reply(value) — encode value to Candid using the current method's return type, then reply.
unsafe extern "C" fn ic_reply(
    _self: *mut ffi::PyObject,
    arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let obj = match PyObjectRef::from_borrowed(arg) {
        Some(o) => o,
        None => { ic_cdk::trap("reply: invalid argument"); }
    };
    let return_type = match crate::CURRENT_RETURN_TYPE.as_ref() {
        Some(rt) => rt.clone(),
        None => { ic_cdk::trap("reply: no return type set (not inside a canister method?)"); }
    };
    let result_bytes = crate::method_dispatch::encode_python_to_candid(&obj, &return_type);
    ic_cdk::api::call::reply_raw(&result_bytes);
    PyObjectRef::none().into_ptr()
}

// ─── Stable memory: grow/read/write ──────────────────────────────────────────

unsafe extern "C" fn ic_stable_grow(
    _self: *mut ffi::PyObject,
    arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let obj = match PyObjectRef::from_borrowed(arg) {
        Some(o) => o,
        None => return core::ptr::null_mut(),
    };
    let new_pages: u32 = match obj.extract_u64() {
        Ok(v) => match fits(v, "stable_grow: new_pages") { Ok(x) => x, Err(e) => return e.raise() },
        Err(e) => return raise_argument_error("stable_grow: expected int argument", e),
    };
    match ic_cdk::api::stable::stable_grow(new_pages) {
        Ok(old_size) => match PyObjectRef::from_i64(old_size as i64) {
            Ok(obj) => obj.into_ptr(),
            Err(_) => core::ptr::null_mut(),
        },
        Err(_) => match PyObjectRef::from_i64(-1) {
            Ok(obj) => obj.into_ptr(),
            Err(_) => core::ptr::null_mut(),
        },
    }
}

/// ic.stable_read(offset, length) -> bytes
unsafe extern "C" fn ic_stable_read(
    _self: *mut ffi::PyObject,
    args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let args_tuple = match basilisk_cpython::PyTuple::from_object_unchecked(args) {
        Some(t) => t,
        None => return raise_type_error("stable_read: expected tuple args"),
    };
    if args_tuple.len() != 2 {
        return raise_type_error("stable_read: expected 2 arguments (offset, length)");
    }
    let offset: u32 = match args_tuple.get_item(0) {
        Some(o) => match o.extract_u64() { Ok(v) => match fits(v, "stable_read: offset") { Ok(x) => x, Err(e) => return e.raise() }, Err(e) => return raise_argument_error("stable_read: offset must be int", e), },
        None => return raise_type_error("stable_read: missing offset"),
    };
    let length: u32 = match args_tuple.get_item(1) {
        Some(o) => match o.extract_u64() { Ok(v) => match fits(v, "stable_read: length") { Ok(x) => x, Err(e) => return e.raise() }, Err(e) => return raise_argument_error("stable_read: length must be int", e), },
        None => return raise_type_error("stable_read: missing length"),
    };
    let mut buf = vec![0u8; length as usize];
    ic_cdk::api::stable::stable_read(offset, &mut buf);
    match PyObjectRef::from_bytes(&buf) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

/// ic.stable_write(offset, data: bytes)
unsafe extern "C" fn ic_stable_write(
    _self: *mut ffi::PyObject,
    args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let args_tuple = match basilisk_cpython::PyTuple::from_object_unchecked(args) {
        Some(t) => t,
        None => return raise_type_error("stable_write: expected tuple args"),
    };
    if args_tuple.len() != 2 {
        return raise_type_error("stable_write: expected 2 arguments (offset, data)");
    }
    let offset: u32 = match args_tuple.get_item(0) {
        Some(o) => match o.extract_u64() { Ok(v) => match fits(v, "stable_write: offset") { Ok(x) => x, Err(e) => return e.raise() }, Err(e) => return raise_argument_error("stable_write: offset must be int", e), },
        None => return raise_type_error("stable_write: missing offset"),
    };
    let data = match args_tuple.get_item(1) {
        Some(o) => match o.extract_bytes() { Ok(b) => b, Err(e) => return raise_argument_error("stable_write: data must be bytes", e), },
        None => return raise_type_error("stable_write: missing data"),
    };
    ic_cdk::api::stable::stable_write(offset, &data);
    PyObjectRef::none().into_ptr()
}

unsafe extern "C" fn ic_stable64_grow(
    _self: *mut ffi::PyObject,
    arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let obj = match PyObjectRef::from_borrowed(arg) {
        Some(o) => o,
        None => return core::ptr::null_mut(),
    };
    let new_pages: u64 = match obj.extract_u64() {
        Ok(v) => v,
        Err(e) => return raise_argument_error("stable64_grow: expected int argument", e),
    };
    match ic_cdk::api::stable::stable64_grow(new_pages) {
        Ok(old_size) => match PyObjectRef::from_i64(old_size as i64) {
            Ok(obj) => obj.into_ptr(),
            Err(_) => core::ptr::null_mut(),
        },
        Err(_) => match PyObjectRef::from_i64(-1) {
            Ok(obj) => obj.into_ptr(),
            Err(_) => core::ptr::null_mut(),
        },
    }
}

/// ic.stable64_read(offset, length) -> bytes
unsafe extern "C" fn ic_stable64_read(
    _self: *mut ffi::PyObject,
    args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let args_tuple = match basilisk_cpython::PyTuple::from_object_unchecked(args) {
        Some(t) => t,
        None => return raise_type_error("stable64_read: expected tuple args"),
    };
    if args_tuple.len() != 2 {
        return raise_type_error("stable64_read: expected 2 arguments (offset, length)");
    }
    let offset = match args_tuple.get_item(0) {
        Some(o) => match o.extract_u64() { Ok(v) => v, Err(e) => return raise_argument_error("stable64_read: offset must be int", e), },
        None => return raise_type_error("stable64_read: missing offset"),
    };
    let length = match args_tuple.get_item(1) {
        Some(o) => match o.extract_u64() { Ok(v) => v, Err(e) => return raise_argument_error("stable64_read: length must be int", e), },
        None => return raise_type_error("stable64_read: missing length"),
    };
    let length: usize = match fits(length, "stable64_read: length") {
        Ok(n) => n,
        Err(e) => return e.raise(),
    };
    let mut buf = vec![0u8; length];
    ic_cdk::api::stable::stable64_read(offset, &mut buf);
    match PyObjectRef::from_bytes(&buf) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

/// ic.stable64_write(offset, data: bytes)
unsafe extern "C" fn ic_stable64_write(
    _self: *mut ffi::PyObject,
    args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let args_tuple = match basilisk_cpython::PyTuple::from_object_unchecked(args) {
        Some(t) => t,
        None => return raise_type_error("stable64_write: expected tuple args"),
    };
    if args_tuple.len() != 2 {
        return raise_type_error("stable64_write: expected 2 arguments (offset, data)");
    }
    let offset = match args_tuple.get_item(0) {
        Some(o) => match o.extract_u64() { Ok(v) => v, Err(e) => return raise_argument_error("stable64_write: offset must be int", e), },
        None => return raise_type_error("stable64_write: missing offset"),
    };
    let data = match args_tuple.get_item(1) {
        Some(o) => match o.extract_bytes() { Ok(b) => b, Err(e) => return raise_argument_error("stable64_write: data must be bytes", e), },
        None => return raise_type_error("stable64_write: missing data"),
    };
    ic_cdk::api::stable::stable64_write(offset, &data);
    PyObjectRef::none().into_ptr()
}

/// ic.is_controller(principal) -> bool
/// Check if the given principal is a controller of this canister.
/// Accepts a Principal object (with ._text or .to_str()) or a plain string.
unsafe extern "C" fn ic_is_controller(
    _self: *mut ffi::PyObject,
    arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let obj = match PyObjectRef::from_borrowed(arg) {
        Some(o) => o,
        None => return core::ptr::null_mut(),
    };
    // Extract principal text: a str, or a Principal's ._text. An argument it
    // cannot read raises; it is never taken for a controller.
    let text = match obj.extract_str() {
        Err(e) if e.type_name == "TypeError" => obj.get_attr("_text").and_then(|t| t.extract_str()),
        read => read,
    };
    let principal_text = match text {
        Ok(text) => text,
        Err(e) => return raise_argument_error("is_controller: expected a Principal or string argument", e),
    };
    let principal = match candid::Principal::from_text(&principal_text) {
        Ok(p) => p,
        Err(e) => return raise_value_error(&format!("is_controller: invalid principal: {}", e)),
    };
    let result = ic_cdk::api::is_controller(&principal);
    PyObjectRef::from_bool(result).into_ptr()
}

// ─── Timers ──────────────────────────────────────────────────────────────────

/// What a timer runs. A callable is held by the timer itself, so it is
/// released with the timer: once a one-shot timer has run, or when a timer
/// is cleared; an interval keeps its own until then. A str names a
/// function in __main__, looked up when the timer fires.
enum TimerCallback {
    Callable(PyObjectRef),
    Named(String),
}

fn timer_callback(callback: PyObjectRef) -> TimerCallback {
    match callback.extract_str() {
        Ok(name) => TimerCallback::Named(name),
        Err(_) => TimerCallback::Callable(callback),
    }
}

/// Run a timer's callback, and drive it if it returns a generator.
unsafe fn run_timer_callback(callback: &TimerCallback) {
    let (py_func, label) = match callback {
        TimerCallback::Callable(func) => (func.clone(), "timer callback".to_string()),
        TimerCallback::Named(name) => {
            let interpreter = crate::INTERPRETER_OPTION.as_mut()
                .expect("SystemError: missing python interpreter");
            let func = interpreter.get_global(name).unwrap_or_else(|e| {
                ic_cdk::trap(&format!("Timer callback '{}' not found: {}", name, e.to_rust_err_string()));
            });
            (func, name.clone())
        }
    };
    let empty = basilisk_cpython::PyTuple::new(Vec::new()).unwrap();
    match py_func.call(&empty.into_object(), None) {
        Ok(result) => {
            // If the callback returns a generator, drive it async
            if result.has_attr("send") {
                ic_cdk::spawn(async move {
                    let _ = crate::drive_generator(result, &label).await;
                });
            }
        }
        Err(e) => {
            ic_cdk::println!("Timer callback '{}' error: {}", label, e.to_rust_err_string());
        }
    }
}

/// ic.set_timer(delay_secs, callback) -> timer_id
unsafe extern "C" fn ic_set_timer(
    _self: *mut ffi::PyObject,
    args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let args_tuple = match basilisk_cpython::PyTuple::from_object_unchecked(args) {
        Some(t) => t,
        None => return raise_type_error("set_timer: expected tuple args"),
    };
    if args_tuple.len() != 2 {
        return raise_type_error("set_timer: expected 2 arguments (delay_secs, callback)");
    }
    let delay_secs = match args_tuple.get_item(0) {
        Some(o) => match o.extract_u64() { Ok(v) => v, Err(e) => return raise_argument_error("set_timer: delay must be int (seconds)", e), },
        None => return raise_type_error("set_timer: missing delay"),
    };
    let callback = match args_tuple.get_item(1) {
        Some(o) => o,
        None => return raise_type_error("set_timer: missing callback"),
    };

    let callback = timer_callback(callback);

    let delay = std::time::Duration::from_secs(delay_secs);
    let timer_id = ic_cdk_timers::set_timer(delay, move || run_timer_callback(&callback));

    // Return timer_id as int
    let id_val = timer_id.data().as_ffi() as u64;
    match PyObjectRef::from_u64(id_val) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

/// ic.set_timer_interval(interval_secs, callback) -> timer_id
unsafe extern "C" fn ic_set_timer_interval(
    _self: *mut ffi::PyObject,
    args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let args_tuple = match basilisk_cpython::PyTuple::from_object_unchecked(args) {
        Some(t) => t,
        None => return raise_type_error("set_timer_interval: expected tuple args"),
    };
    if args_tuple.len() != 2 {
        return raise_type_error("set_timer_interval: expected 2 arguments (interval_secs, callback)");
    }
    let interval_secs = match args_tuple.get_item(0) {
        Some(o) => match o.extract_u64() { Ok(v) => v, Err(e) => return raise_argument_error("set_timer_interval: interval must be int (seconds)", e), },
        None => return raise_type_error("set_timer_interval: missing interval"),
    };
    let callback = match args_tuple.get_item(1) {
        Some(o) => o,
        None => return raise_type_error("set_timer_interval: missing callback"),
    };

    let callback = timer_callback(callback);

    let interval = std::time::Duration::from_secs(interval_secs);
    let timer_id = ic_cdk_timers::set_timer_interval(interval, move || run_timer_callback(&callback));

    let id_val = timer_id.data().as_ffi() as u64;
    match PyObjectRef::from_u64(id_val) {
        Ok(obj) => obj.into_ptr(),
        Err(_) => core::ptr::null_mut(),
    }
}

/// ic.clear_timer(timer_id)
unsafe extern "C" fn ic_clear_timer(
    _self: *mut ffi::PyObject,
    arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let obj = match PyObjectRef::from_borrowed(arg) {
        Some(o) => o,
        None => return core::ptr::null_mut(),
    };
    let id_val: u64 = match obj.extract_u64() {
        Ok(v) => v,
        Err(e) => return raise_argument_error("clear_timer: expected int argument", e),
    };
    let key_data = slotmap::KeyData::from_ffi(id_val);
    let timer_id = ic_cdk_timers::TimerId::from(key_data);
    ic_cdk_timers::clear_timer(timer_id);
    PyObjectRef::none().into_ptr()
}

// ─── Cross-canister calls ────────────────────────────────────────────────────

/// ic.call_raw(canister_id: Principal, method: str, args_raw: bytes, cycles: int) -> bytes
/// Returns a future-like that resolves to the raw Candid response bytes.
/// For now, this is synchronous (blocking) since CPython doesn't support IC async natively.
unsafe extern "C" fn ic_call_raw(
    _self: *mut ffi::PyObject,
    args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let args_tuple = match basilisk_cpython::PyTuple::from_object_unchecked(args) {
        Some(t) => t,
        None => { ic_cdk::trap("call_raw: expected tuple args"); }
    };
    if args_tuple.len() < 3 {
        ic_cdk::trap("call_raw: expected at least 3 arguments (canister_id, method, args_raw)");
    }
    // For now, trap with a clear message — async cross-canister calls require generator/async support
    ic_cdk::trap("call_raw: cross-canister calls are not yet supported in CPython mode. This requires async/generator support (Tier 2).");
}

/// ic.call_raw128 — same as call_raw but with 128-bit cycles
unsafe extern "C" fn ic_call_raw128(
    _self: *mut ffi::PyObject,
    _args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    ic_cdk::trap("call_raw128: cross-canister calls are not yet supported in CPython mode. This requires async/generator support (Tier 2).");
}

/// ic.notify_raw(canister_id, method, args_raw, cycles=0) -> NotifyResult
/// Fire-and-forget notification — no response expected.
/// Returns {"Ok": None} on success, {"Err": <RejectionCode>} on failure.
unsafe extern "C" fn ic_notify_raw(
    _self: *mut ffi::PyObject,
    args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let args_tuple = match basilisk_cpython::PyTuple::from_object_unchecked(args) {
        Some(t) => t,
        None => return raise_type_error("notify_raw: expected tuple args"),
    };
    if args_tuple.len() < 3 {
        return raise_type_error("notify_raw: expected at least 3 arguments (canister_id, method, args_raw)");
    }

    // Extract canister_id (Principal): a Principal (to_str) or its text
    let canister_id_obj = args_tuple.get_item(0).unwrap();
    let canister_id_text = match canister_id_obj.get_attr("to_str") {
        Ok(to_str) => basilisk_cpython::PyTuple::empty()
            .and_then(|empty| to_str.call(&empty.into_object(), None))
            .and_then(|text| text.extract_str()),
        Err(_) => canister_id_obj.extract_str(),
    };
    let canister_id_str = match canister_id_text {
        Ok(text) => text,
        Err(e) => return raise_argument_error("notify_raw: canister_id must be a Principal or its text", e),
    };
    let principal = match candid::Principal::from_text(&canister_id_str) {
        Ok(p) => p,
        Err(e) => return raise_value_error(&format!("notify_raw: invalid principal: {}", e)),
    };

    let method = match args_tuple.get_item(1).unwrap().extract_str() {
        Ok(m) => m,
        Err(e) => return raise_argument_error("notify_raw: method must be str", e),
    };
    let args_raw = match args_tuple.get_item(2).unwrap().extract_bytes() {
        Ok(b) => b,
        Err(e) => return raise_argument_error("notify_raw: args_raw must be bytes", e),
    };

    // Extract cycles (optional, default 0)
    let cycles: u128 = match args_tuple.get_item(3).map(|c| c.extract_u128()) {
        Some(Ok(c)) => c,
        Some(Err(e)) => return raise_argument_error("notify_raw: cycles must be a non-negative int", e),
        None => 0,
    };

    // Call ic_cdk notify_raw
    let result = ic_cdk::api::call::notify_raw(principal, &method, &args_raw, cycles);

    // Build result dict: {"Ok": None} or {"Err": <rejection_code_str>}
    let dict = basilisk_cpython::PyDict::new().unwrap_or_else(|e| {
        ic_cdk::trap(&format!("notify_raw: failed to create dict: {}", e.to_rust_err_string()));
    });

    match result {
        Ok(()) => {
            dict.set_item_str("Ok", &PyObjectRef::none()).unwrap_or_else(|e| {
                ic_cdk::trap(&format!("notify_raw: set Ok failed: {}", e.to_rust_err_string()));
            });
        }
        Err(reject_code) => {
            let code_str = match reject_code {
                ic_cdk::api::call::RejectionCode::NoError => "NoError",
                ic_cdk::api::call::RejectionCode::SysFatal => "SysFatal",
                ic_cdk::api::call::RejectionCode::SysTransient => "SysTransient",
                ic_cdk::api::call::RejectionCode::DestinationInvalid => "DestinationInvalid",
                ic_cdk::api::call::RejectionCode::CanisterReject => "CanisterReject",
                ic_cdk::api::call::RejectionCode::CanisterError => "CanisterError",
                _ => "Unknown",
            };
            // Return as variant dict: {"Err": {"SysFatal": None}} etc.
            let inner_dict = basilisk_cpython::PyDict::new().unwrap_or_else(|e| {
                ic_cdk::trap(&format!("notify_raw: inner dict: {}", e.to_rust_err_string()));
            });
            inner_dict.set_item_str(code_str, &PyObjectRef::none()).unwrap_or_else(|e| {
                ic_cdk::trap(&format!("notify_raw: set code: {}", e.to_rust_err_string()));
            });
            dict.set_item_str("Err", &inner_dict.into_object()).unwrap_or_else(|e| {
                ic_cdk::trap(&format!("notify_raw: set Err failed: {}", e.to_rust_err_string()));
            });
        }
    }

    dict.into_object().into_ptr()
}

/// _basilisk_ic.notify_service_call(service_call) -> NotifyResult dict
/// Takes a _ServiceCall object, encodes its args, and sends a one-way notification.
unsafe extern "C" fn ic_notify_service_call(
    _self: *mut ffi::PyObject,
    arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let service_call = match PyObjectRef::from_borrowed(arg) {
        Some(o) => o,
        None => return raise_type_error("notify_service_call: invalid argument"),
    };

    let principal_text = match service_call
        .get_attr("canister_principal")
        .and_then(|p| p.get_attr("_text"))
        .and_then(|t| t.extract_str())
    {
        Ok(text) => text,
        Err(e) => return raise_argument_error("notify_service_call: canister_principal must be a Principal", e),
    };
    let principal = match candid::Principal::from_text(&principal_text) {
        Ok(p) => p,
        Err(e) => return raise_value_error(&format!("notify_service_call: invalid principal: {}", e)),
    };
    let method_name = match service_call.get_attr("method_name").and_then(|m| m.extract_str()) {
        Ok(m) => m,
        Err(e) => return raise_argument_error("notify_service_call: method_name must be str", e),
    };
    let payment = match crate::method_dispatch::payment_of(&service_call) {
        Ok(p) => p,
        Err(e) => return e.raise(),
    };

    // Encode args using the same logic as method_dispatch::encode_service_call_args
    let args_raw = crate::method_dispatch::encode_service_call_args(&service_call);

    // Send notification
    let result = ic_cdk::api::call::notify_raw(principal, &method_name, &args_raw, payment);

    // Build result dict
    let dict = basilisk_cpython::PyDict::new().unwrap_or_else(|e| {
        ic_cdk::trap(&format!("notify_service_call: dict: {}", e.to_rust_err_string()));
    });

    match result {
        Ok(()) => {
            dict.set_item_str("Ok", &PyObjectRef::none()).unwrap_or_else(|e| {
                ic_cdk::trap(&format!("notify_service_call: set Ok: {}", e.to_rust_err_string()));
            });
        }
        Err(reject_code) => {
            let code_str = match reject_code {
                ic_cdk::api::call::RejectionCode::NoError => "NoError",
                ic_cdk::api::call::RejectionCode::SysFatal => "SysFatal",
                ic_cdk::api::call::RejectionCode::SysTransient => "SysTransient",
                ic_cdk::api::call::RejectionCode::DestinationInvalid => "DestinationInvalid",
                ic_cdk::api::call::RejectionCode::CanisterReject => "CanisterReject",
                ic_cdk::api::call::RejectionCode::CanisterError => "CanisterError",
                _ => "Unknown",
            };
            let inner_dict = basilisk_cpython::PyDict::new().unwrap_or_else(|e| {
                ic_cdk::trap(&format!("notify_service_call: inner dict: {}", e.to_rust_err_string()));
            });
            inner_dict.set_item_str(code_str, &PyObjectRef::none()).unwrap_or_else(|e| {
                ic_cdk::trap(&format!("notify_service_call: set code: {}", e.to_rust_err_string()));
            });
            dict.set_item_str("Err", &inner_dict.into_object()).unwrap_or_else(|e| {
                ic_cdk::trap(&format!("notify_service_call: set Err: {}", e.to_rust_err_string()));
            });
        }
    }

    dict.into_object().into_ptr()
}

// ─── Stable structures ──────────────────────────────────────────────────────
// All functions take memory_id (u8) as first arg and operate on opaque bytes.

/// Helper: extract memory_id (u8) from a PyObject.
unsafe fn extract_mem_id(obj: *mut ffi::PyObject) -> u8 {
    let o = PyObjectRef::from_borrowed(obj).expect("extract_mem_id: null");
    fits(o.extract_u64().expect("extract_mem_id: not int"), "memory_id")
        .unwrap_or_else(|e| ic_cdk::trap(&e.to_rust_err_string()))
}

/// Helper: build a Python list of bytes objects from Vec<Vec<u8>>.
unsafe fn vec_bytes_to_pylist(items: Vec<Vec<u8>>) -> *mut ffi::PyObject {
    let list = ffi::PyList_New(items.len() as ffi::Py_ssize_t);
    for (i, data) in items.into_iter().enumerate() {
        let py = PyObjectRef::from_bytes(&data).expect("list: from_bytes");
        ffi::PyList_SetItem(list, i as ffi::Py_ssize_t, py.into_ptr());
    }
    list
}

// --- BTreeMap ---

unsafe extern "C" fn ic_smap_init(
    _self: *mut ffi::PyObject, arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    crate::stable_structures::smap_init(extract_mem_id(arg));
    PyObjectRef::none().into_ptr()
}

unsafe extern "C" fn ic_smap_insert(
    _self: *mut ffi::PyObject, args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let t = basilisk_cpython::PyTuple::from_object_unchecked(args).expect("smap_insert: tuple");
    let id = extract_mem_id(t.get_item(0).unwrap().as_ptr());
    let key = t.get_item(1).unwrap().extract_bytes().expect("smap_insert: key bytes");
    let val = t.get_item(2).unwrap().extract_bytes().expect("smap_insert: val bytes");
    match crate::stable_structures::smap_insert(id, key, val) {
        Some(prev) => PyObjectRef::from_bytes(&prev).unwrap().into_ptr(),
        None => PyObjectRef::none().into_ptr(),
    }
}

unsafe extern "C" fn ic_smap_get(
    _self: *mut ffi::PyObject, args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let t = basilisk_cpython::PyTuple::from_object_unchecked(args).expect("smap_get: tuple");
    let id = extract_mem_id(t.get_item(0).unwrap().as_ptr());
    let key = t.get_item(1).unwrap().extract_bytes().expect("smap_get: key bytes");
    match crate::stable_structures::smap_get(id, &key) {
        Some(val) => PyObjectRef::from_bytes(&val).unwrap().into_ptr(),
        None => PyObjectRef::none().into_ptr(),
    }
}

unsafe extern "C" fn ic_smap_remove(
    _self: *mut ffi::PyObject, args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let t = basilisk_cpython::PyTuple::from_object_unchecked(args).expect("smap_remove: tuple");
    let id = extract_mem_id(t.get_item(0).unwrap().as_ptr());
    let key = t.get_item(1).unwrap().extract_bytes().expect("smap_remove: key bytes");
    match crate::stable_structures::smap_remove(id, &key) {
        Some(prev) => PyObjectRef::from_bytes(&prev).unwrap().into_ptr(),
        None => PyObjectRef::none().into_ptr(),
    }
}

unsafe extern "C" fn ic_smap_contains_key(
    _self: *mut ffi::PyObject, args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let t = basilisk_cpython::PyTuple::from_object_unchecked(args).expect("smap_contains_key: tuple");
    let id = extract_mem_id(t.get_item(0).unwrap().as_ptr());
    let key = t.get_item(1).unwrap().extract_bytes().expect("smap_contains_key: key bytes");
    PyObjectRef::from_bool(crate::stable_structures::smap_contains_key(id, &key)).into_ptr()
}

unsafe extern "C" fn ic_smap_len(
    _self: *mut ffi::PyObject, arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    PyObjectRef::from_u64(crate::stable_structures::smap_len(extract_mem_id(arg))).unwrap().into_ptr()
}

unsafe extern "C" fn ic_smap_keys(
    _self: *mut ffi::PyObject, arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    vec_bytes_to_pylist(crate::stable_structures::smap_keys(extract_mem_id(arg)))
}

/// Helper: build a Python list of `(bytes, bytes)` tuples from key/value pairs.
unsafe fn pairs_to_pylist(items: Vec<(Vec<u8>, Vec<u8>)>) -> *mut ffi::PyObject {
    let list = ffi::PyList_New(items.len() as ffi::Py_ssize_t);
    for (i, (k, v)) in items.into_iter().enumerate() {
        let pk = PyObjectRef::from_bytes(&k).unwrap();
        let pv = PyObjectRef::from_bytes(&v).unwrap();
        let tup = basilisk_cpython::PyTuple::new(vec![pk, pv]).unwrap();
        ffi::PyList_SetItem(list, i as ffi::Py_ssize_t, tup.into_object().into_ptr());
    }
    list
}

unsafe extern "C" fn ic_smap_items(
    _self: *mut ffi::PyObject, arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    pairs_to_pylist(crate::stable_structures::smap_items(extract_mem_id(arg)))
}

/// `smap_range(memory_id, start: bytes, end: bytes, limit: int) -> list[(bytes, bytes)]`
/// Empty `end` means unbounded.
unsafe extern "C" fn ic_smap_range(
    _self: *mut ffi::PyObject, args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let t = basilisk_cpython::PyTuple::from_object_unchecked(args).expect("smap_range: tuple");
    let id = extract_mem_id(t.get_item(0).unwrap().as_ptr());
    let start = t.get_item(1).unwrap().extract_bytes().expect("smap_range: start bytes");
    let end = t.get_item(2).unwrap().extract_bytes().expect("smap_range: end bytes");
    let limit: usize = fits(t.get_item(3).unwrap().extract_u64().expect("smap_range: limit int"), "smap_range: limit")
        .unwrap_or_else(|e| ic_cdk::trap(&e.to_rust_err_string()));
    pairs_to_pylist(crate::stable_structures::smap_range(id, &start, &end, limit))
}

// --- BTreeSet ---

unsafe extern "C" fn ic_sset_init(
    _self: *mut ffi::PyObject, arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    crate::stable_structures::sset_init(extract_mem_id(arg));
    PyObjectRef::none().into_ptr()
}

unsafe extern "C" fn ic_sset_insert(
    _self: *mut ffi::PyObject, args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let t = basilisk_cpython::PyTuple::from_object_unchecked(args).expect("sset_insert: tuple");
    let id = extract_mem_id(t.get_item(0).unwrap().as_ptr());
    let key = t.get_item(1).unwrap().extract_bytes().expect("sset_insert: key bytes");
    PyObjectRef::from_bool(crate::stable_structures::sset_insert(id, key)).into_ptr()
}

unsafe extern "C" fn ic_sset_remove(
    _self: *mut ffi::PyObject, args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let t = basilisk_cpython::PyTuple::from_object_unchecked(args).expect("sset_remove: tuple");
    let id = extract_mem_id(t.get_item(0).unwrap().as_ptr());
    let key = t.get_item(1).unwrap().extract_bytes().expect("sset_remove: key bytes");
    PyObjectRef::from_bool(crate::stable_structures::sset_remove(id, &key)).into_ptr()
}

unsafe extern "C" fn ic_sset_contains(
    _self: *mut ffi::PyObject, args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let t = basilisk_cpython::PyTuple::from_object_unchecked(args).expect("sset_contains: tuple");
    let id = extract_mem_id(t.get_item(0).unwrap().as_ptr());
    let key = t.get_item(1).unwrap().extract_bytes().expect("sset_contains: key bytes");
    PyObjectRef::from_bool(crate::stable_structures::sset_contains(id, &key)).into_ptr()
}

unsafe extern "C" fn ic_sset_len(
    _self: *mut ffi::PyObject, arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    PyObjectRef::from_u64(crate::stable_structures::sset_len(extract_mem_id(arg))).unwrap().into_ptr()
}

unsafe extern "C" fn ic_sset_items(
    _self: *mut ffi::PyObject, arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    vec_bytes_to_pylist(crate::stable_structures::sset_items(extract_mem_id(arg)))
}

// --- Vec ---

unsafe extern "C" fn ic_svec_init(
    _self: *mut ffi::PyObject, arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    crate::stable_structures::svec_init(extract_mem_id(arg));
    PyObjectRef::none().into_ptr()
}

unsafe extern "C" fn ic_svec_get(
    _self: *mut ffi::PyObject, args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let t = basilisk_cpython::PyTuple::from_object_unchecked(args).expect("svec_get: tuple");
    let id = extract_mem_id(t.get_item(0).unwrap().as_ptr());
    let idx = t.get_item(1).unwrap().extract_u64().expect("svec_get: index");
    match crate::stable_structures::svec_get(id, idx) {
        Some(val) => PyObjectRef::from_bytes(&val).unwrap().into_ptr(),
        None => PyObjectRef::none().into_ptr(),
    }
}

unsafe extern "C" fn ic_svec_push(
    _self: *mut ffi::PyObject, args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let t = basilisk_cpython::PyTuple::from_object_unchecked(args).expect("svec_push: tuple");
    let id = extract_mem_id(t.get_item(0).unwrap().as_ptr());
    let val = t.get_item(1).unwrap().extract_bytes().expect("svec_push: val bytes");
    crate::stable_structures::svec_push(id, val);
    PyObjectRef::none().into_ptr()
}

unsafe extern "C" fn ic_svec_pop(
    _self: *mut ffi::PyObject, arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    match crate::stable_structures::svec_pop(extract_mem_id(arg)) {
        Some(val) => PyObjectRef::from_bytes(&val).unwrap().into_ptr(),
        None => PyObjectRef::none().into_ptr(),
    }
}

unsafe extern "C" fn ic_svec_set(
    _self: *mut ffi::PyObject, args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let t = basilisk_cpython::PyTuple::from_object_unchecked(args).expect("svec_set: tuple");
    let id = extract_mem_id(t.get_item(0).unwrap().as_ptr());
    let idx = t.get_item(1).unwrap().extract_u64().expect("svec_set: index");
    let val = t.get_item(2).unwrap().extract_bytes().expect("svec_set: val bytes");
    crate::stable_structures::svec_set(id, idx, val);
    PyObjectRef::none().into_ptr()
}

unsafe extern "C" fn ic_svec_len(
    _self: *mut ffi::PyObject, arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    PyObjectRef::from_u64(crate::stable_structures::svec_len(extract_mem_id(arg))).unwrap().into_ptr()
}

// --- Log ---

unsafe extern "C" fn ic_slog_init(
    _self: *mut ffi::PyObject, args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let t = basilisk_cpython::PyTuple::from_object_unchecked(args).expect("slog_init: tuple");
    let id_index = extract_mem_id(t.get_item(0).unwrap().as_ptr());
    let id_data = extract_mem_id(t.get_item(1).unwrap().as_ptr());
    crate::stable_structures::slog_init(id_index, id_data);
    PyObjectRef::none().into_ptr()
}

unsafe extern "C" fn ic_slog_append(
    _self: *mut ffi::PyObject, args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let t = basilisk_cpython::PyTuple::from_object_unchecked(args).expect("slog_append: tuple");
    let id = extract_mem_id(t.get_item(0).unwrap().as_ptr());
    let val = t.get_item(1).unwrap().extract_bytes().expect("slog_append: val bytes");
    PyObjectRef::from_u64(crate::stable_structures::slog_append(id, val)).unwrap().into_ptr()
}

unsafe extern "C" fn ic_slog_get(
    _self: *mut ffi::PyObject, args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let t = basilisk_cpython::PyTuple::from_object_unchecked(args).expect("slog_get: tuple");
    let id = extract_mem_id(t.get_item(0).unwrap().as_ptr());
    let idx = t.get_item(1).unwrap().extract_u64().expect("slog_get: index");
    match crate::stable_structures::slog_get(id, idx) {
        Some(val) => PyObjectRef::from_bytes(&val).unwrap().into_ptr(),
        None => PyObjectRef::none().into_ptr(),
    }
}

unsafe extern "C" fn ic_slog_len(
    _self: *mut ffi::PyObject, arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    PyObjectRef::from_u64(crate::stable_structures::slog_len(extract_mem_id(arg))).unwrap().into_ptr()
}

// --- Cell ---

unsafe extern "C" fn ic_scell_init(
    _self: *mut ffi::PyObject, args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let t = basilisk_cpython::PyTuple::from_object_unchecked(args).expect("scell_init: tuple");
    let id = extract_mem_id(t.get_item(0).unwrap().as_ptr());
    let default = t.get_item(1).unwrap().extract_bytes().expect("scell_init: default bytes");
    crate::stable_structures::scell_init(id, default);
    PyObjectRef::none().into_ptr()
}

unsafe extern "C" fn ic_scell_get(
    _self: *mut ffi::PyObject, arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    PyObjectRef::from_bytes(&crate::stable_structures::scell_get(extract_mem_id(arg))).unwrap().into_ptr()
}

unsafe extern "C" fn ic_scell_set(
    _self: *mut ffi::PyObject, args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let t = basilisk_cpython::PyTuple::from_object_unchecked(args).expect("scell_set: tuple");
    let id = extract_mem_id(t.get_item(0).unwrap().as_ptr());
    let val = t.get_item(1).unwrap().extract_bytes().expect("scell_set: val bytes");
    crate::stable_structures::scell_set(id, val);
    PyObjectRef::none().into_ptr()
}

// --- MinHeap ---

unsafe extern "C" fn ic_sheap_init(
    _self: *mut ffi::PyObject, arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    crate::stable_structures::sheap_init(extract_mem_id(arg));
    PyObjectRef::none().into_ptr()
}

unsafe extern "C" fn ic_sheap_push(
    _self: *mut ffi::PyObject, args: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    let t = basilisk_cpython::PyTuple::from_object_unchecked(args).expect("sheap_push: tuple");
    let id = extract_mem_id(t.get_item(0).unwrap().as_ptr());
    let val = t.get_item(1).unwrap().extract_bytes().expect("sheap_push: val bytes");
    crate::stable_structures::sheap_push(id, val);
    PyObjectRef::none().into_ptr()
}

unsafe extern "C" fn ic_sheap_pop(
    _self: *mut ffi::PyObject, arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    match crate::stable_structures::sheap_pop(extract_mem_id(arg)) {
        Some(val) => PyObjectRef::from_bytes(&val).unwrap().into_ptr(),
        None => PyObjectRef::none().into_ptr(),
    }
}

unsafe extern "C" fn ic_sheap_peek(
    _self: *mut ffi::PyObject, arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    match crate::stable_structures::sheap_peek(extract_mem_id(arg)) {
        Some(val) => PyObjectRef::from_bytes(&val).unwrap().into_ptr(),
        None => PyObjectRef::none().into_ptr(),
    }
}

unsafe extern "C" fn ic_sheap_len(
    _self: *mut ffi::PyObject, arg: *mut ffi::PyObject,
) -> *mut ffi::PyObject {
    PyObjectRef::from_u64(crate::stable_structures::sheap_len(extract_mem_id(arg))).unwrap().into_ptr()
}
