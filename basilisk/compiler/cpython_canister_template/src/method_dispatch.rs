//! Generic method dispatch using dynamic Candid.
//!
//! Instead of generating typed Rust functions per canister method,
//! this module provides a single generic dispatcher that:
//! 1. Reads raw Candid bytes from the IC message
//! 2. Decodes them dynamically using candid::IDLArgs
//! 3. Converts IDLValue arguments to Python objects
//! 4. Calls the named Python function
//! 5. Converts the Python return value back to an IDLValue
//! 6. Encodes and replies with raw Candid bytes

use crate::wasm_data::{MethodInfo, METHOD_METADATA, TYPE_DEFS, LIFECYCLE};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Call a user-defined lifecycle hook (init, post_upgrade, pre_upgrade, etc.).
/// Reads the lifecycle metadata from LIFECYCLE global, decodes any Candid init args,
/// and calls the corresponding Python function.
pub fn call_lifecycle_hook(hook_name: &str) {
    clear_stale_python_error();
    let hook_info = unsafe {
        LIFECYCLE
            .as_ref()
            .and_then(|lc| lc.get(hook_name))
    };

    let hook_info = match hook_info {
        Some(info) => info,
        None => return, // No user-defined hook for this lifecycle event
    };

    let function_name = &hook_info.name;

    ensure_cpython_initialized();
    let interpreter = unsafe { crate::INTERPRETER_OPTION.as_mut() }
        .unwrap_or_else(|| {
            ic_cdk::trap("SystemError: missing python interpreter");
        });

    let py_func = interpreter
        .get_global(function_name)
        .unwrap_or_else(|e| {
            ic_cdk::trap(&format!(
                "Lifecycle function '{}' not found: {}",
                function_name,
                e.to_rust_err_string()
            ));
        });

    // Decode init args if the hook takes parameters (e.g. @init with args)
    let args = if !hook_info.params.is_empty() {
        let arg_bytes = ic_cdk::api::call::arg_data_raw();
        decode_candid_args_to_python(&arg_bytes, &hook_info.params)
    } else {
        Vec::new()
    };

    let args_tuple = basilisk_cpython::PyTuple::new(args).unwrap_or_else(|e| {
        ic_cdk::trap(&format!(
            "Failed to create args tuple for '{}': {}",
            function_name,
            e.to_rust_err_string()
        ));
    });

    let py_result = py_func
        .call(&args_tuple.into_object(), None)
        .unwrap_or_else(|e| {
            ic_cdk::trap(&format!(
                "Error calling lifecycle '{}': {}",
                function_name,
                e.to_rust_err_string()
            ));
        });

    // If the lifecycle hook returns a generator (async with yield), drive it
    if py_result.has_attr("send") {
        let func_name = function_name.clone();
        ic_cdk::spawn(async move {
            drive_generator(py_result, &func_name).await;
        });
    }
}

/// Call a Python function by name with no arguments.
/// Silently returns if CPython is not initialized or the function doesn't exist.
/// Used for internal hooks like _basilisk_load_files.
pub fn call_python_function(func_name: &str) {
    if !unsafe { crate::CPYTHON_INIT_DONE } {
        return;
    }
    let interpreter = match unsafe { crate::INTERPRETER_OPTION.as_mut() } {
        Some(i) => i,
        None => return,
    };
    let py_func = match interpreter.get_global(func_name) {
        Ok(f) => f,
        Err(_) => return, // Function not found, silently skip
    };
    let empty = basilisk_cpython::PyTuple::new(Vec::new()).unwrap();
    if let Err(e) = py_func.call(&empty.into_object(), None) {
        ic_cdk::println!("Warning: {}() failed: {}", func_name, e.to_rust_err_string());
    }
}

/// Execute a guard function before the main method.
/// Guard functions return a dict: {"Ok": None} to allow, {"Err": "message"} to reject.
/// If the guard throws an exception, the call is rejected with the exception message.
fn execute_guard(guard_name: &str) {
    ensure_cpython_initialized();
    let interpreter = unsafe { crate::INTERPRETER_OPTION.as_mut() }
        .unwrap_or_else(|| {
            ic_cdk::trap("SystemError: missing python interpreter");
        });

    let guard_func = interpreter
        .get_global(guard_name)
        .unwrap_or_else(|e| {
            ic_cdk::trap(&format!(
                "Guard function '{}' not found: {}",
                guard_name,
                e.to_rust_err_string()
            ));
        });

    let empty_args = basilisk_cpython::PyTuple::new(Vec::new()).unwrap_or_else(|e| {
        ic_cdk::trap(&format!(
            "Failed to create empty args: {}",
            e.to_rust_err_string()
        ));
    });

    let result = match guard_func.call(&empty_args.into_object(), None) {
        Ok(r) => r,
        Err(e) => {
            ic_cdk::trap(&format!(
                "Guard function '{}' threw an exception: {}",
                guard_name,
                e.to_rust_err_string()
            ));
        }
    };

    // Guard must return a dict with {"Ok": None} or {"Err": "message"}.
    // Validate the result type and structure, producing meaningful error messages.

    // Get the Python type name of the result
    let type_name = result.type_name();

    // Check if the result is a dict-like object (has get_item_str capability)
    let has_ok = result.get_item_str("Ok");
    let has_err = result.get_item_str("Err");

    if has_ok.is_err() && has_err.is_err() {
        // Not a dict or doesn't have Ok/Err keys
        ic_cdk::trap(&format!(
            "TypeError: expected Result but received {}",
            type_name
        ));
    }

    // Check for "Err" key first
    if let Ok(err_val) = has_err {
        if !err_val.is_none() {
            // Validate that err value is a string
            match err_val.extract_str() {
                Ok(s) => ic_cdk::trap(&s),
                Err(_) => {
                    let err_type = err_val.type_name();
                    ic_cdk::trap(&format!(
                        "TypeError: Expected type 'str' but '{}' found",
                        err_type
                    ));
                }
            }
        }
    }

    // Check for "Ok" key — if present, validate it's None, then allow the call
    if let Ok(ok_val) = has_ok {
        if ok_val.is_none() {
            return; // Guard passed
        }
        // Ok value must be None
        let ok_type = ok_val.type_name();
        ic_cdk::trap(&format!(
            "TypeError: expected NoneType but received {}",
            ok_type
        ));
    }

    // Neither "Ok" nor "Err" key found in the dict
    ic_cdk::trap(&format!(
        "TypeError: expected Result but received {}",
        type_name
    ));
}

/// Clear a Python exception that an earlier message left set.
///
/// Every conversion fetches its own error, so this should find nothing; if
/// one slipped through and was committed, later CPython calls would
/// misbehave until an upgrade.
fn clear_stale_python_error() {
    unsafe {
        if !basilisk_cpython::ffi::PyErr_Occurred().is_null() {
            let stale = basilisk_cpython::PyError::fetch();
            ic_cdk::println!("Cleared a pending Python exception: {}", stale.type_name);
        }
    }
}

/// The pending Python exception as an error message, clearing it.
fn python_error() -> String {
    basilisk_cpython::PyError::fetch().to_rust_err_string()
}

/// Main entry point for canister method execution.
/// Called by execute_query_method / execute_update_method from lib.rs.
pub fn execute_canister_method(method_index: i32, _is_update: bool) {
    clear_stale_python_error();
    let method_info = unsafe {
        METHOD_METADATA
            .as_ref()
            .and_then(|meta| meta.get(method_index as usize))
            .unwrap_or_else(|| {
                ic_cdk::trap(&format!("Invalid method index: {}", method_index));
            })
    };

    let function_name = &method_info.name;

    // Execute guard function if present
    if let Some(guard_name) = &method_info.guard {
        if guard_name == "guard_against_non_controllers" {
            // Built-in guard: use efficient Rust-level is_controller check
            if !ic_cdk::api::is_controller(&ic_cdk::api::caller()) {
                ic_cdk::trap("Not Authorized: only controllers of this canister may call this method");
            }
        } else {
            execute_guard(guard_name);
        }
    }

    // Get raw Candid argument bytes from the IC message
    let arg_bytes = ic_cdk::api::call::arg_data_raw();

    // Decode Candid arguments dynamically
    let args = if arg_bytes.len() <= 6 && method_info.params.is_empty() {
        // No arguments expected — common case for simple queries
        Vec::new()
    } else {
        decode_candid_args_to_python(&arg_bytes, &method_info.params)
    };

    // Call the Python function
    ensure_cpython_initialized();

    // Set current return type so ic.reply() can encode properly
    unsafe {
        crate::CURRENT_RETURN_TYPE = Some(method_info.returns.clone());
    }

    let interpreter = unsafe { crate::INTERPRETER_OPTION.as_mut() }
        .unwrap_or_else(|| {
            ic_cdk::trap("SystemError: missing python interpreter");
        });

    let py_func = interpreter
        .get_global(function_name)
        .unwrap_or_else(|e| {
            ic_cdk::trap(&format!(
                "Function '{}' not found: {}",
                function_name,
                e.to_rust_err_string()
            ));
        });

    let args_tuple = basilisk_cpython::PyTuple::new(args).unwrap_or_else(|e| {
        ic_cdk::trap(&format!(
            "Failed to create args tuple: {}",
            e.to_rust_err_string()
        ));
    });

    let py_result = py_func
        .call(&args_tuple.into_object(), None)
        .unwrap_or_else(|e| {
            ic_cdk::trap(&format!(
                "Error calling '{}': {}",
                function_name,
                e.to_rust_err_string()
            ));
        });

    // For async methods (generators), spawn the async driver
    if method_info.is_async {
        let return_type = method_info.returns.clone();
        let manual_reply = method_info.manual_reply;
        let func_name = function_name.clone();
        execute_async_generator(py_result, return_type, manual_reply, func_name);
        return;
    }

    // For Manual[T] methods, the Python function already called ic.reply()
    if method_info.manual_reply {
        return;
    }

    // Encode result back to Candid and reply
    let result_bytes = encode_python_to_candid(&py_result, &method_info.returns);
    ic_cdk::api::call::reply_raw(&result_bytes);
}

/// Drive a Python generator through async cross-canister calls.
/// The generator yields `_ServiceCall` objects which we execute via `ic_cdk::api::call::call_raw`,
/// and we send the results back via `gen.send(result)`. When the generator raises StopIteration,
/// we extract the return value and reply.
fn execute_async_generator(
    generator: basilisk_cpython::PyObjectRef,
    return_type: String,
    manual_reply: bool,
    func_name: String,
) {
    ic_cdk::spawn(async move {
        let result = drive_generator(generator, &func_name).await;

        if manual_reply {
            return;
        }
        let result_bytes = encode_python_to_candid(&result, &return_type);
        ic_cdk::api::call::reply_raw(&result_bytes);
    });
}

/// Recursively drive a Python generator. Handles both _ServiceCall yields (IC calls)
/// and nested generator yields (sub-generators that themselves yield _ServiceCall objects).
/// Returns the generator's return value (from StopIteration.value).
pub fn drive_generator(
    generator: basilisk_cpython::PyObjectRef,
    func_name: &str,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = basilisk_cpython::PyObjectRef> + 'static>> {
    let func_name = func_name.to_string();
    Box::pin(async move {
        let gen = generator;
        let mut send_value = basilisk_cpython::PyObjectRef::none();

        loop {
            clear_stale_python_error();
            let result = gen.call_method_one_arg("send", &send_value);

            match result {
                Ok(yielded) => {
                    // Check if yielded value is a _ServiceCall (has canister_principal attr)
                    if yielded.has_attr("canister_principal") {
                        // It's a _ServiceCall — make the IC inter-canister call
                        let return_raw = yielded.has_attr("_return_raw");
                        // Extract optional return type hint for typed decoding
                        let return_type_hint = return_type_hint_of(&yielded);
                        let call_result = perform_service_call(&yielded).await;
                        send_value = match call_result {
                            Ok(raw_bytes) => {
                                let decoded = if return_raw {
                                    // call_raw: return raw bytes, Python decodes with ic.candid_decode()
                                    basilisk_cpython::PyObjectRef::from_bytes(&raw_bytes)
                                        .map_err(|e| e.to_rust_err_string())
                                } else {
                                    decode_candid_response_typed(&raw_bytes, return_type_hint.as_deref())
                                };
                                match decoded {
                                    Ok(py_val) => make_python_dict_result("Ok", py_val),
                                    Err(msg) => make_python_dict_result("Err", python_text(&msg)),
                                }
                            }
                            Err((rejection_code, msg)) => {
                                let code_num = match rejection_code {
                                    ic_cdk::api::call::RejectionCode::NoError => 0,
                                    ic_cdk::api::call::RejectionCode::SysFatal => 1,
                                    ic_cdk::api::call::RejectionCode::SysTransient => 2,
                                    ic_cdk::api::call::RejectionCode::DestinationInvalid => 3,
                                    ic_cdk::api::call::RejectionCode::CanisterReject => 4,
                                    ic_cdk::api::call::RejectionCode::CanisterError => 5,
                                    _ => 99,
                                };
                                let err_msg = format!("Rejection code {}, {}", code_num, msg);
                                make_python_dict_result("Err", python_text(&err_msg))
                            }
                        };
                    } else if yielded.has_attr("send") {
                        // It's a sub-generator — recursively drive it
                        send_value = drive_generator(yielded, &func_name).await;
                    } else {
                        // Unknown yielded type — pass it through as-is
                        send_value = yielded;
                    }
                }
                Err(e) => {
                    if e.type_name == "StopIteration" {
                        return e.value.unwrap_or_else(basilisk_cpython::PyObjectRef::none);
                    } else {
                        ic_cdk::trap(&format!(
                            "Error in async method '{}': {}",
                            func_name,
                            e.to_rust_err_string()
                        ));
                    }
                }
            }
        }
    })
}

/// The `_return_candid_type` of a yielded call: absent or None means no hint.
fn return_type_hint_of(service_call: &basilisk_cpython::PyObjectRef) -> Option<String> {
    if !service_call.has_attr("_return_candid_type") {
        return None;
    }
    let hint = service_call.get_attr("_return_candid_type").unwrap_or_else(|e| {
        ic_cdk::trap(&format!("_return_candid_type: {}", e.to_rust_err_string()));
    });
    if hint.is_none() {
        return None;
    }
    Some(hint.extract_str().unwrap_or_else(|e| {
        ic_cdk::trap(&format!("_return_candid_type must be str: {}", e.to_rust_err_string()));
    }))
}

/// A Python str for text the canister made itself; trapping is the only
/// answer if even that cannot be allocated.
fn python_text(text: &str) -> basilisk_cpython::PyObjectRef {
    basilisk_cpython::PyObjectRef::from_str(text).unwrap_or_else(|e| {
        ic_cdk::trap(&format!("Failed to create str: {}", e.to_rust_err_string()));
    })
}

/// The cycles a call carries: its `payment` attribute, 0 when it has none.
pub fn payment_of(service_call: &basilisk_cpython::PyObjectRef) -> Result<u128, basilisk_cpython::PyError> {
    if !service_call.has_attr("payment") {
        return Ok(0);
    }
    service_call.get_attr("payment").and_then(|p| p.extract_u128()).map_err(|e| {
        basilisk_cpython::PyError::new(&e.type_name, &format!("_ServiceCall payment must be a non-negative int: {}", e.message))
    })
}

/// Extract fields from a Python _ServiceCall object and make an IC inter-canister call.
async fn perform_service_call(
    service_call: &basilisk_cpython::PyObjectRef,
) -> Result<Vec<u8>, (ic_cdk::api::call::RejectionCode, String)> {
    // Extract canister_principal — may be a plain string (from ic.call_raw)
    // or a Principal Python object with ._text attribute.
    let py_principal = service_call
        .get_attr("canister_principal")
        .unwrap_or_else(|e| {
            ic_cdk::trap(&format!("_ServiceCall missing canister_principal: {}", e));
        });

    // Try direct string extraction first (ic.call_raw passes a plain string),
    // then fall back to ._text (Service-based calls pass a Principal object).
    let principal_text = py_principal
        .extract_str()
        .or_else(|_| {
            py_principal
                .get_attr("_text")
                .and_then(|t| t.extract_str())
        })
        .unwrap_or_else(|e| {
            ic_cdk::trap(&format!("Cannot extract principal text: {}", e));
        });

    let ic_principal = candid::Principal::from_text(&principal_text).unwrap_or_else(|e| {
        ic_cdk::trap(&format!("Invalid principal '{}': {}", principal_text, e));
    });

    // Extract method_name
    let method_name = service_call
        .get_attr("method_name")
        .and_then(|m| m.extract_str())
        .unwrap_or_else(|e| {
            ic_cdk::trap(&format!("_ServiceCall missing method_name: {}", e));
        });

    let payment = payment_of(service_call).unwrap_or_else(|e| ic_cdk::trap(&e.to_rust_err_string()));

    // Encode args to Candid
    // The args field is a tuple of Python objects — encode them generically
    let args_raw = encode_service_call_args(service_call);

    ic_cdk::api::call::call_raw128(ic_principal, &method_name, &args_raw, payment).await
}

/// Encode the args from a _ServiceCall to Candid bytes.
///
/// Encoding priority:
/// 1. **Typed encoding** — if `_python_call_args` and `_candid_arg_type` are set,
///    encode via `python_to_idl_value` + `to_bytes_with_types`.  This produces a
///    Candid binary whose type table faithfully reflects the full type, including
///    `func ... query` annotations required by the IC management canister for HTTP
///    transform functions.
/// 2. **Pre-encoded raw bytes** — `_raw_args` from the text-based encoding path
///    (via `_to_candid_text` → `candid_encode`).  Used as fallback or for
///    `ic.call_raw` / `ic.call_raw128`.
/// 3. **Generic fallback** — iterate over `.args` and encode each as text.
///
/// A value that none of these can encode traps: the call is never sent with
/// fewer or emptier arguments than the Python code gave.
pub fn encode_service_call_args(service_call: &basilisk_cpython::PyObjectRef) -> Vec<u8> {
    // --- Priority 1: typed encoding via _python_call_args + _candid_arg_type ---
    if let (Ok(call_args), Ok(arg_type_obj)) = (
        service_call.get_attr("_python_call_args"),
        service_call.get_attr("_candid_arg_type"),
    ) {
        if let Ok(arg_type_str) = arg_type_obj.extract_str() {
            let length = unsafe { basilisk_cpython::ffi::PyObject_Length(call_args.as_ptr()) };
            if length < 0 {
                ic_cdk::trap(&format!("_python_call_args: {}", python_error()));
            }
            if length > 0 {
                let type_defs = unsafe { TYPE_DEFS.as_ref() }.cloned().unwrap_or_default();
                let mut idl_values = Vec::new();
                let mut all_ok = true;
                for i in 0..length {
                    let idx = basilisk_cpython::PyObjectRef::from_i64(i as i64).unwrap();
                    if let Ok(item) = call_args.get_item(&idx) {
                        match python_to_idl_value(&item, &arg_type_str) {
                            Ok(val) => idl_values.push(val),
                            Err(_) => { all_ok = false; break; }
                        }
                    } else {
                        all_ok = false;
                        break;
                    }
                }
                if all_ok && !idl_values.is_empty() {
                    if let Some(candid_type) = type_str_to_candid_type(&arg_type_str, &type_defs) {
                        let types: Vec<candid::types::Type> = idl_values.iter().map(|_| candid_type.clone()).collect();
                        let idl_args = candid::IDLArgs::new(&idl_values);
                        if let Ok(bytes) = idl_args.to_bytes_with_types(&candid_type_env(), &types) {
                            return bytes;
                        }
                    }
                }
            }
        }
    }

    // --- Priority 2: pre-encoded raw args (from text path or ic.call_raw) ---
    // None means the text path could not encode the arguments either.
    if let Ok(raw_args) = service_call.get_attr("_raw_args") {
        if raw_args.is_none() {
            ic_cdk::trap("Failed to encode the call's arguments to Candid");
        }
        if let Ok(bytes) = raw_args.extract_bytes() {
            return bytes;
        }
    }

    // --- Priority 3: generic fallback ---
    let py_args = match service_call.get_attr("args") {
        Ok(a) => a,
        Err(_) => return vec![0x44, 0x49, 0x44, 0x4c, 0x00, 0x00], // DIDL empty
    };

    let length = unsafe { basilisk_cpython::ffi::PyObject_Length(py_args.as_ptr()) };
    if length < 0 {
        ic_cdk::trap(&format!("Call args: {}", python_error()));
    }
    if length == 0 {
        return vec![0x44, 0x49, 0x44, 0x4c, 0x00, 0x00]; // DIDL empty
    }

    let mut idl_values = Vec::new();
    for i in 0..length {
        let idx = basilisk_cpython::PyObjectRef::from_i64(i as i64).unwrap();
        let item = py_args.get_item(&idx).unwrap_or_else(|e| {
            ic_cdk::trap(&format!("Call arg {}: {}", i, e.to_rust_err_string()));
        });
        let val = python_to_idl_value(&item, "text").unwrap_or_else(|e| {
            ic_cdk::trap(&format!("Call arg {}: {}", i, e));
        });
        idl_values.push(val);
    }

    let idl_args = candid::IDLArgs::new(&idl_values);
    idl_args.to_bytes().unwrap_or_else(|e| {
        ic_cdk::trap(&format!("Failed to encode the call's arguments to Candid: {}", e));
    })
}

/// Decode Candid response bytes to a Python object with optional type hint.
/// If a type hint is provided, tries typed decoding first (handles opaque references),
/// then typeless decoding. A reply that neither can read is an error, which
/// the caller hands to Python as the call's Err.
fn decode_candid_response_typed(
    raw_bytes: &[u8],
    type_hint: Option<&str>,
) -> Result<basilisk_cpython::PyObjectRef, String> {
    if raw_bytes.is_empty() {
        return Ok(basilisk_cpython::PyObjectRef::none());
    }

    // Try typed decoding if we have a type hint
    if let Some(hint) = type_hint {
        if let Ok(result) = decode_with_type_hint(raw_bytes, hint) {
            return Ok(result);
        }
        // Fall through to typeless decoding
    }

    // Typeless decoding
    let idl_args = crate::candid_limits::decode(raw_bytes)
        .map_err(|e| format!("Failed to decode the reply: {}", e))?;
    match idl_args.args.into_iter().next() {
        Some(first_val) => idl_value_to_python(&first_val)
            .map_err(|e| format!("Failed to convert the reply to Python: {}", e)),
        None => Ok(basilisk_cpython::PyObjectRef::none()),
    }
}

/// Decode Candid bytes using a type hint string parsed via candid_parser.
fn decode_with_type_hint(raw_bytes: &[u8], type_hint: &str) -> Result<basilisk_cpython::PyObjectRef, String> {
    // Build a minimal .did source containing the type definition
    let did_source = format!("type __Return = {}; service : {{ __m : () -> (__Return) }}", type_hint);
    let (env, _) = candid_parser::utils::CandidSource::Text(&did_source)
        .load()
        .map_err(|e| format!("Failed to parse type hint '{}': {}", type_hint, e))?;

    let return_type = env.find_type("__Return")
        .map_err(|e| format!("Type __Return not found: {}", e))?;

    let idl_args = crate::candid_limits::decode_with_types(raw_bytes, &env, &[return_type.clone()])
        .map_err(|e| format!("Typed decode failed: {}", e))?;

    if let Some(first_val) = idl_args.args.into_iter().next() {
        idl_value_to_python(&first_val).map_err(|e| format!("IDL to Python failed: {}", e))
    } else {
        Ok(basilisk_cpython::PyObjectRef::none())
    }
}

/// Create a Python CallResult instance with Ok or Err.
/// Falls back to a plain dict if the CallResult class isn't available.
fn make_python_dict_result(key: &str, value: basilisk_cpython::PyObjectRef) -> basilisk_cpython::PyObjectRef {
    // Try to create a real CallResult instance
    let interpreter = unsafe { crate::INTERPRETER_OPTION.as_mut() };
    if let Some(interp) = interpreter {
        if let Ok(cls) = interp.get_global("CallResult") {
            let (ok_val, err_val) = if key == "Ok" {
                (value.clone(), basilisk_cpython::PyObjectRef::none())
            } else {
                (basilisk_cpython::PyObjectRef::none(), value.clone())
            };
            // Call CallResult(ok=..., err=...)
            let ok_key = basilisk_cpython::PyObjectRef::from_str("ok").unwrap();
            let err_key = basilisk_cpython::PyObjectRef::from_str("err").unwrap();
            let kwargs = basilisk_cpython::PyDict::new().unwrap();
            for (k, v) in [(&ok_key, &ok_val), (&err_key, &err_val)] {
                kwargs.set_item(k, v).unwrap_or_else(|e| {
                    ic_cdk::trap(&format!("Failed to build CallResult: {}", e));
                });
            }
            let empty_args = basilisk_cpython::PyTuple::new(Vec::new()).unwrap();
            if let Ok(instance) = cls.call(&empty_args.into_object(), Some(&kwargs.into_object())) {
                return instance;
            }
        }
    }
    // Fallback: plain dict
    let dict = basilisk_cpython::PyDict::new().unwrap_or_else(|e| {
        ic_cdk::trap(&format!("Failed to create dict: {}", e));
    });
    dict.set_item_str(key, &value).unwrap_or_else(|e| {
        ic_cdk::trap(&format!("Failed to build call result: {}", e));
    });
    dict.into_object()
}

/// Ensure CPython is initialized. Traps if not.
fn ensure_cpython_initialized() {
    if unsafe { crate::CPYTHON_INIT_DONE } {
        return;
    }
    ic_cdk::trap(
        "CPython not initialized. canister_init should have completed initialization.",
    );
}

/// Decode raw Candid bytes into Python objects using dynamic IDLArgs.
/// Uses parameter type info from method metadata to resolve record field hashes
/// back to their original names via TYPE_DEFS.
fn decode_candid_args_to_python(
    arg_bytes: &[u8],
    params: &[crate::wasm_data::ParamInfo],
) -> Vec<basilisk_cpython::PyObjectRef> {
    let idl_args = crate::candid_limits::decode(arg_bytes).unwrap_or_else(|e| {
        ic_cdk::trap(&format!("Failed to decode Candid args: {}", e));
    });

    let type_defs = unsafe { TYPE_DEFS.as_ref() };
    let empty_map = HashMap::new();
    let type_defs = type_defs.unwrap_or(&empty_map);

    idl_args
        .args
        .into_iter()
        .enumerate()
        .map(|(i, idl_value)| {
            let expected_type = params.get(i).map(|p| p.candid_type.as_str());
            idl_value_to_python_typed(&idl_value, expected_type, type_defs)
                .unwrap_or_else(|e| {
                    let param_name = params
                        .get(i)
                        .map(|p| p.name.as_str())
                        .unwrap_or("unknown");
                    ic_cdk::trap(&format!(
                        "Failed to convert arg '{}' to Python: {}",
                        param_name, e
                    ));
                })
        })
        .collect()
}

/// Convert a candid::IDLValue to a Python object (convenience wrapper without type info).
pub fn idl_value_to_python(
    value: &candid::IDLValue,
) -> Result<basilisk_cpython::PyObjectRef, String> {
    let type_defs = unsafe { TYPE_DEFS.as_ref() };
    let empty_map = HashMap::new();
    let type_defs = type_defs.unwrap_or(&empty_map);
    idl_value_to_python_typed(value, None, type_defs)
}

/// Convert a candid::IDLValue to a Python object with type information.
/// When `expected_type` is provided, Record/Variant field hashes are mapped back
/// to their original names using the type definitions, and types are threaded
/// recursively through nested structures.
fn idl_value_to_python_typed(
    value: &candid::IDLValue,
    expected_type: Option<&str>,
    type_defs: &HashMap<String, String>,
) -> Result<basilisk_cpython::PyObjectRef, String> {
    use candid::IDLValue;

    // Resolve named type references (e.g. "ExtensionCallArgs" → "record { ... }")
    // Resolved only for the values whose type has parts; most values are primitives.
    let resolved = || expected_type.map(|t| resolve_type(t, type_defs));

    match value {
        IDLValue::Null => Ok(basilisk_cpython::PyObjectRef::none()),
        IDLValue::Bool(b) => Ok(basilisk_cpython::PyObjectRef::from_bool(*b)),
        IDLValue::Text(s) => basilisk_cpython::PyObjectRef::from_str(s)
            .map_err(|e| e.to_rust_err_string()),
        // A nat or int is built directly when it fits 64 bits, else from its
        // decimal digits; CPython's limit on digits applies, as to int(text).
        IDLValue::Nat(n) => match u64::try_from(&n.0) {
            Ok(small) => basilisk_cpython::PyObjectRef::from_u64(small),
            Err(_) => basilisk_cpython::PyObjectRef::from_decimal(&n.0.to_string()),
        }
        .map_err(|e| e.to_rust_err_string()),
        IDLValue::Int(n) => match i64::try_from(&n.0) {
            Ok(small) => basilisk_cpython::PyObjectRef::from_i64(small),
            Err(_) => basilisk_cpython::PyObjectRef::from_decimal(&n.0.to_string()),
        }
        .map_err(|e| e.to_rust_err_string()),
        IDLValue::Nat8(n) => basilisk_cpython::PyObjectRef::from_u64(*n as u64)
            .map_err(|e| e.to_rust_err_string()),
        IDLValue::Nat16(n) => basilisk_cpython::PyObjectRef::from_u64(*n as u64)
            .map_err(|e| e.to_rust_err_string()),
        IDLValue::Nat32(n) => basilisk_cpython::PyObjectRef::from_u64(*n as u64)
            .map_err(|e| e.to_rust_err_string()),
        IDLValue::Nat64(n) => basilisk_cpython::PyObjectRef::from_u64(*n)
            .map_err(|e| e.to_rust_err_string()),
        IDLValue::Int8(n) => basilisk_cpython::PyObjectRef::from_i64(*n as i64)
            .map_err(|e| e.to_rust_err_string()),
        IDLValue::Int16(n) => basilisk_cpython::PyObjectRef::from_i64(*n as i64)
            .map_err(|e| e.to_rust_err_string()),
        IDLValue::Int32(n) => basilisk_cpython::PyObjectRef::from_i64(*n as i64)
            .map_err(|e| e.to_rust_err_string()),
        IDLValue::Int64(n) => basilisk_cpython::PyObjectRef::from_i64(*n)
            .map_err(|e| e.to_rust_err_string()),
        IDLValue::Float32(f) => basilisk_cpython::PyObjectRef::from_f64(*f as f64)
            .map_err(|e| e.to_rust_err_string()),
        IDLValue::Float64(f) => basilisk_cpython::PyObjectRef::from_f64(*f)
            .map_err(|e| e.to_rust_err_string()),
        IDLValue::Blob(bytes) => basilisk_cpython::PyObjectRef::from_bytes(bytes)
            .map_err(|e| e.to_rust_err_string()),
        IDLValue::None => Ok(basilisk_cpython::PyObjectRef::none()),
        IDLValue::Opt(inner) => {
            let inner_type = resolved().and_then(|r| {
                let r = r.trim();
                if r.starts_with("opt ") { Some(&r[4..]) } else { None }
            });
            idl_value_to_python_typed(inner.as_ref(), inner_type, type_defs)
        }
        IDLValue::Vec(items) => {
            let elem_type = resolved().and_then(|r| {
                let r = r.trim();
                if r.starts_with("vec ") { Some(&r[4..]) } else { None }
            });
            let py_items: Result<Vec<_>, _> =
                items.iter().map(|item| idl_value_to_python_typed(item, elem_type, type_defs)).collect();
            let items = py_items?;
            unsafe {
                let list = basilisk_cpython::ffi::PyList_New(
                    items.len() as basilisk_cpython::ffi::Py_ssize_t,
                );
                if list.is_null() {
                    return Err("Failed to create Python list".to_string());
                }
                for (i, item) in items.into_iter().enumerate() {
                    basilisk_cpython::ffi::PyList_SetItem(
                        list,
                        i as basilisk_cpython::ffi::Py_ssize_t,
                        item.into_ptr(),
                    );
                }
                basilisk_cpython::PyObjectRef::from_owned(list)
                    .ok_or_else(|| "null list".to_string())
            }
        }
        IDLValue::Record(fields) => {
            // The expected type's fields, or, for a value that arrives without
            // one (a cross-canister response, say), those of the TYPE_DEFS
            // record with the same field hashes.
            let expected = resolved()
                .and_then(|r| compound_type(r, "record"))
                .filter(|record| !record.fields.is_empty());
            let record = expected.or_else(|| {
                let field_ids = fields.iter().map(|f| match &f.id {
                    candid::types::Label::Id(id) | candid::types::Label::Unnamed(id) => *id,
                    candid::types::Label::Named(name) => candid_field_hash(name),
                });
                type_defs_index().record_with_fields(field_ids.collect())
            });

            // Determine if this is a tuple record
            let is_tuple = if let Some(record) = &record {
                record.is_tuple
            } else {
                // Fallback heuristic when no type info: consecutive numeric IDs
                !fields.is_empty()
                    && fields.iter().enumerate().all(|(i, f)| {
                        matches!(&f.id,
                            candid::types::Label::Id(id) | candid::types::Label::Unnamed(id)
                            if *id == i as u32
                        )
                    })
            };

            if is_tuple {
                let py_items: Result<Vec<_>, _> = fields
                    .iter()
                    .enumerate()
                    .map(|(i, f)| {
                        let ft = record.as_ref().and_then(|r| r.fields.get(i)).map(|(_, t)| t.as_str());
                        idl_value_to_python_typed(&f.val, ft, type_defs)
                    })
                    .collect();
                let items = py_items?;
                let tuple = basilisk_cpython::PyTuple::new(items)
                    .map_err(|e| e.to_rust_err_string())?;
                Ok(tuple.into_object())
            } else {
                let dict = basilisk_cpython::PyDict::new()
                    .map_err(|e| e.to_rust_err_string())?;
                for field in fields {
                    let declared = |hash: u32| record.as_ref().and_then(|r| r.by_hash.get(&hash));
                    let (key, field_type): (String, Option<&str>) = match &field.id {
                        candid::types::Label::Named(name) => {
                            let ft = declared(candid_field_hash(name)).map(|(_, t)| t.as_str());
                            // Add back keyword underscore for Python dict key
                            (add_keyword_underscore(name), ft)
                        }
                        candid::types::Label::Id(id) | candid::types::Label::Unnamed(id) => {
                            if let Some((name, typ)) = declared(*id) {
                                (add_keyword_underscore(name), Some(typ.as_str()))
                            } else if let Some(name) = type_defs_index().names.get(id) {
                                (add_keyword_underscore(name), None)
                            } else {
                                (format!("_{}", id), None)
                            }
                        }
                    };
                    let value = idl_value_to_python_typed(&field.val, field_type, type_defs)?;
                    dict.set_item_str(&key, &value)
                        .map_err(|e| e.to_rust_err_string())?;
                }
                Ok(dict.into_object())
            }
        }
        IDLValue::Variant(variant) => {
            // The expected type's cases, or those of the first TYPE_DEFS
            // variant with this case.
            let case_id = match &variant.0.id {
                candid::types::Label::Id(id) | candid::types::Label::Unnamed(id) => *id,
                candid::types::Label::Named(name) => candid_field_hash(name),
            };
            let expected = resolved()
                .and_then(|r| compound_type(r, "variant"))
                .filter(|variant_type| !variant_type.fields.is_empty());
            let variant_type = expected.or_else(|| type_defs_index().variants.get(&case_id).cloned());
            let declared = variant_type.as_ref().and_then(|v| v.by_hash.get(&case_id));

            let dict = basilisk_cpython::PyDict::new()
                .map_err(|e| e.to_rust_err_string())?;
            let (key, case_type) = match &variant.0.id {
                candid::types::Label::Named(name) => {
                    let ct = declared.map(|(_, t)| t.as_str());
                    // Add back keyword underscore for Python dict key
                    (add_keyword_underscore(name), ct)
                }
                candid::types::Label::Id(id) | candid::types::Label::Unnamed(id) => {
                    if let Some((name, typ)) = declared {
                        (add_keyword_underscore(name), Some(typ.as_str()))
                    } else if let Some(name) = type_defs_index().names.get(id) {
                        (add_keyword_underscore(name), None)
                    } else {
                        (format!("_{}", id), None)
                    }
                }
            };
            let value = idl_value_to_python_typed(&variant.0.val, case_type, type_defs)?;
            dict.set_item_str(&key, &value)
                .map_err(|e| e.to_rust_err_string())?;
            Ok(dict.into_object())
        }
        IDLValue::Principal(p) => {
            let text = p.to_text();
            let principal_class = unsafe { crate::PRINCIPAL_CLASS_OPTION.as_ref() }
                .ok_or_else(|| "Principal class not cached".to_string())?;
            let from_str = principal_class
                .get_attr("from_str")
                .map_err(|e| e.to_rust_err_string())?;
            let text_obj = basilisk_cpython::PyObjectRef::from_str(&text)
                .map_err(|e| e.to_rust_err_string())?;
            let args = basilisk_cpython::PyTuple::new(vec![text_obj])
                .map_err(|e| e.to_rust_err_string())?;
            from_str
                .call(&args.into_object(), None)
                .map_err(|e| e.to_rust_err_string())
        }
        IDLValue::Service(p) => {
            // Service → Python Service(principal) so __getattr__ enables cross-canister calls
            let text = p.to_text();
            let principal_class = unsafe { crate::PRINCIPAL_CLASS_OPTION.as_ref() }
                .ok_or_else(|| "Principal class not cached".to_string())?;
            let from_str = principal_class
                .get_attr("from_str")
                .map_err(|e| e.to_rust_err_string())?;
            let text_obj = basilisk_cpython::PyObjectRef::from_str(&text)
                .map_err(|e| e.to_rust_err_string())?;
            let args = basilisk_cpython::PyTuple::new(vec![text_obj])
                .map_err(|e| e.to_rust_err_string())?;
            let principal_obj = from_str
                .call(&args.into_object(), None)
                .map_err(|e| e.to_rust_err_string())?;
            // Wrap in Service(principal) so methods are callable via __getattr__
            let interpreter = unsafe { crate::INTERPRETER_OPTION.as_mut() }
                .ok_or_else(|| "missing interpreter".to_string())?;
            if let Ok(service_cls) = interpreter.get_global("Service") {
                let ctor_args = basilisk_cpython::PyTuple::new(vec![principal_obj.clone()])
                    .map_err(|e| e.to_rust_err_string())?;
                service_cls.call(&ctor_args.into_object(), None)
                    .map_err(|e| e.to_rust_err_string())
            } else {
                // Fallback: return Principal if Service class not available
                Ok(principal_obj)
            }
        }
        IDLValue::Func(p, method) => {
            // Func → Python tuple (Principal, method_name_str)
            let text = p.to_text();
            let principal_class = unsafe { crate::PRINCIPAL_CLASS_OPTION.as_ref() }
                .ok_or_else(|| "Principal class not cached".to_string())?;
            let from_str = principal_class
                .get_attr("from_str")
                .map_err(|e| e.to_rust_err_string())?;
            let text_obj = basilisk_cpython::PyObjectRef::from_str(&text)
                .map_err(|e| e.to_rust_err_string())?;
            let args = basilisk_cpython::PyTuple::new(vec![text_obj])
                .map_err(|e| e.to_rust_err_string())?;
            let principal_py = from_str
                .call(&args.into_object(), None)
                .map_err(|e| e.to_rust_err_string())?;
            let method_py = basilisk_cpython::PyObjectRef::from_str(method)
                .map_err(|e| e.to_rust_err_string())?;
            let tuple = basilisk_cpython::PyTuple::new(vec![principal_py, method_py])
                .map_err(|e| e.to_rust_err_string())?;
            Ok(tuple.into_object())
        }
        _ => {
            // Fallback: convert to string representation
            let s = format!("{:?}", value);
            basilisk_cpython::PyObjectRef::from_str(&s)
                .map_err(|e| e.to_rust_err_string())
        }
    }
}

/// Convert a Python object to Candid bytes based on the expected return type.
pub fn encode_python_to_candid(
    py_result: &basilisk_cpython::PyObjectRef,
    return_type: &str,
) -> Vec<u8> {
    // For void (empty return type), encode zero Candid args.
    // The .did declares () -> () so the agent expects no return values.
    if return_type.is_empty() {
        let idl_args = candid::IDLArgs::new(&[]);
        return idl_args.to_bytes().unwrap_or_else(|e| {
            ic_cdk::trap(&format!("Failed to encode void Candid result: {}", e));
        });
    }

    let idl_value = python_to_idl_value(py_result, return_type).unwrap_or_else(|e| {
        // The type of the result, never its content: the reject goes back to the caller.
        ic_cdk::trap(&format!(
            "Failed to convert Python result to Candid: {} (return_type='{}', result type {})",
            e, return_type, py_result.type_name()
        ));
    });

    let idl_args = candid::IDLArgs::new(&[idl_value]);

    // Try typed serialization first — this correctly handles vecs of mixed
    // variants by providing the full type to annotate_type which fixes
    // variant indices.
    let type_defs = unsafe { TYPE_DEFS.as_ref() }.map(|m| m.clone()).unwrap_or_default();
    if let Some(candid_type) = type_str_to_candid_type(return_type, &type_defs) {
        if let Ok(bytes) = idl_args.to_bytes_with_types(&candid_type_env(), &[candid_type]) {
            return bytes;
        }
    }

    // Fallback to untyped serialization (works for simple types / single variants)
    idl_args.to_bytes().unwrap_or_else(|e| {
        ic_cdk::trap(&format!("Failed to encode Candid result: {}", e));
    })
}

/// Convert a Candid type string into a `candid::types::Type` for typed serialization.
///
/// A TYPE_DEFS name becomes a reference into `candid_type_env()`, so a
/// recursive type is whole at any depth. Returns None when any part of the
/// type cannot be represented, rather than leaving that part out.
fn type_str_to_candid_type(
    type_str: &str,
    type_defs: &HashMap<String, String>,
) -> Option<candid::types::Type> {
    type_str_to_candid_type_inner(type_str, type_defs, 0)
}

fn type_str_to_candid_type_inner(
    type_str: &str,
    type_defs: &HashMap<String, String>,
    depth: usize,
) -> Option<candid::types::Type> {
    use candid::types::internal::{TypeInner, Field};
    if depth > 64 {
        return None; // types spelt out this deep inline; names do not count
    }
    let trimmed = type_str.trim();
    if is_type_name(trimmed) && type_defs.contains_key(trimmed) {
        return Some(TypeInner::Var(trimmed.to_string()).into());
    }
    let ty: candid::types::Type = match trimmed {
        "" | "null" => TypeInner::Null.into(),
        "bool" => TypeInner::Bool.into(),
        "nat" => TypeInner::Nat.into(),
        "int" => TypeInner::Int.into(),
        "nat8" => TypeInner::Nat8.into(),
        "nat16" => TypeInner::Nat16.into(),
        "nat32" => TypeInner::Nat32.into(),
        "nat64" => TypeInner::Nat64.into(),
        "int8" => TypeInner::Int8.into(),
        "int16" => TypeInner::Int16.into(),
        "int32" => TypeInner::Int32.into(),
        "int64" => TypeInner::Int64.into(),
        "float32" => TypeInner::Float32.into(),
        "float64" => TypeInner::Float64.into(),
        "text" => TypeInner::Text.into(),
        "blob" => TypeInner::Vec(TypeInner::Nat8.into()).into(),
        "principal" => TypeInner::Principal.into(),
        "empty" => TypeInner::Empty.into(),
        "reserved" => TypeInner::Reserved.into(),
        s if s.starts_with("opt ") => {
            let inner = type_str_to_candid_type_inner(&s[4..], type_defs, depth + 1)?;
            TypeInner::Opt(inner).into()
        }
        s if s.starts_with("vec ") => {
            let inner = type_str_to_candid_type_inner(&s[4..], type_defs, depth + 1)?;
            TypeInner::Vec(inner).into()
        }
        s => {
            if let Some(inner) = strip_compound_wrapper(s, "record") {
                let fields = parse_fields(inner);
                let mut candid_fields = fields.iter().map(|(name, ty)| {
                    Some(Field {
                        id: std::rc::Rc::new(candid_name_to_label(name)),
                        ty: type_str_to_candid_type_inner(ty, type_defs, depth + 1)?,
                    })
                }).collect::<Option<Vec<Field>>>()?;
                candid_fields.sort_by(|a, b| a.id.get_id().cmp(&b.id.get_id()));
                TypeInner::Record(candid_fields).into()
            } else if let Some(inner) = strip_compound_wrapper(s, "variant") {
                let cases = parse_fields(inner);
                let mut candid_fields = cases.iter().map(|(name, ty)| {
                    Some(Field {
                        id: std::rc::Rc::new(candid_name_to_label(name)),
                        ty: type_str_to_candid_type_inner(ty, type_defs, depth + 1)?,
                    })
                }).collect::<Option<Vec<Field>>>()?;
                candid_fields.sort_by(|a, b| a.id.get_id().cmp(&b.id.get_id()));
                TypeInner::Variant(candid_fields).into()
            } else if let Some(inner) = strip_compound_wrapper(s, "service") {
                // Parse service { method_name : sig; ... }
                let method_strs = parse_fields(inner);
                let mut methods: Vec<(String, candid::types::Type)> = Vec::new();
                for (name, sig) in &method_strs {
                    methods.push((name.clone(), parse_func_signature(sig, type_defs, depth + 1)?));
                }
                TypeInner::Service(methods).into()
            } else if s.starts_with("func ") {
                let sig = &s[5..]; // strip "func "
                return parse_func_signature(sig, type_defs, depth + 1);
            } else {
                return None; // Unknown type
            }
        }
    };
    Some(ty)
}

// ─── Candid type string parsing ──────────────────────────────────────────────

/// Resolve a Candid type string, expanding named type references via TYPE_DEFS.
fn resolve_type<'a>(candid_type: &'a str, type_defs: &'a HashMap<String, String>) -> &'a str {
    let trimmed = candid_type.trim();
    if is_type_name(trimmed) {
        if let Some(def) = type_defs.get(trimmed) {
            return def.as_str();
        }
    }
    trimmed
}

/// Whether a trimmed type string is a name, rather than a type spelt out.
fn is_type_name(trimmed: &str) -> bool {
    !trimmed.starts_with("record")
        && !trimmed.starts_with("variant")
        && !trimmed.starts_with("opt ")
        && !trimmed.starts_with("vec ")
        && !trimmed.contains(' ')
        && !trimmed.contains('{')
}

/// TYPE_DEFS as candid types, for the names that `type_str_to_candid_type`
/// leaves as references. A definition that cannot be represented is left
/// out, so encoding with a type that names it fails rather than guesses.
fn candid_type_env() -> Rc<candid::TypeEnv> {
    thread_local! {
        static ENV: RefCell<Option<Rc<candid::TypeEnv>>> = RefCell::new(None);
    }
    ENV.with(|cell| {
        if let Some(env) = cell.borrow().as_ref() {
            return env.clone();
        }
        let type_defs = unsafe { TYPE_DEFS.as_ref() };
        let empty = HashMap::new();
        let defs = type_defs.unwrap_or(&empty);
        let mut env = candid::TypeEnv::new();
        for (name, def) in defs {
            if let Some(ty) = type_str_to_candid_type(def, defs) {
                env.0.insert(name.clone(), ty);
            }
        }
        let env = Rc::new(env);
        if type_defs.is_some() {
            *cell.borrow_mut() = Some(env.clone());
        }
        env
    })
}

/// Parse field definitions from inside `record { ... }` or `variant { ... }`.
/// Returns a list of (field_name, field_type_string) pairs.
fn parse_fields(inner: &str) -> Vec<(String, String)> {
    let mut fields = Vec::new();
    let mut depth = 0;
    let mut current = String::new();

    for ch in inner.chars() {
        match ch {
            '{' => {
                depth += 1;
                current.push(ch);
            }
            '}' => {
                depth -= 1;
                current.push(ch);
            }
            ';' if depth == 0 => {
                let trimmed = current.trim().to_string();
                if !trimmed.is_empty() {
                    fields.push(trimmed);
                }
                current.clear();
            }
            _ => {
                current.push(ch);
            }
        }
    }
    let trimmed = current.trim().to_string();
    if !trimmed.is_empty() {
        fields.push(trimmed);
    }

    fields
        .iter()
        .map(|f| {
            if let Some(colon_pos) = f.find(':') {
                let raw_name = f[..colon_pos].trim();
                // Strip surrounding double quotes from Candid reserved-word field names
                let name = if raw_name.starts_with('"') && raw_name.ends_with('"') && raw_name.len() >= 2 {
                    raw_name[1..raw_name.len() - 1].to_string()
                } else {
                    raw_name.to_string()
                };
                let type_str = f[colon_pos + 1..].trim().to_string();
                (name, type_str)
            } else {
                (f.clone(), "null".to_string())
            }
        })
        .collect()
}

/// Find the position of the closing ')' that matches the '(' at `open_pos`.
fn find_matching_paren(s: &str, open_pos: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 0i32;
    for i in open_pos..bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Parse a comma-separated list of Candid type strings into a Vec<Type>.
fn parse_type_list(
    s: &str,
    type_defs: &HashMap<String, String>,
    depth: usize,
) -> Option<Vec<candid::types::Type>> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Some(Vec::new());
    }
    let mut types = Vec::new();
    let mut current = String::new();
    let mut paren_depth = 0i32;
    let mut brace_depth = 0i32;
    for ch in trimmed.chars() {
        match ch {
            '(' => { paren_depth += 1; current.push(ch); }
            ')' => { paren_depth -= 1; current.push(ch); }
            '{' => { brace_depth += 1; current.push(ch); }
            '}' => { brace_depth -= 1; current.push(ch); }
            ',' if paren_depth == 0 && brace_depth == 0 => {
                let t = current.trim().to_string();
                if !t.is_empty() {
                    types.push(type_str_to_candid_type_inner(&t, type_defs, depth + 1)?);
                }
                current.clear();
            }
            _ => { current.push(ch); }
        }
    }
    let t = current.trim().to_string();
    if !t.is_empty() {
        types.push(type_str_to_candid_type_inner(&t, type_defs, depth + 1)?);
    }
    Some(types)
}

/// Parse a Candid function signature string like `(text, nat64) -> (bool) query`
/// into a `candid::types::Type` (TypeInner::Func).
fn parse_func_signature(
    sig: &str,
    type_defs: &HashMap<String, String>,
    depth: usize,
) -> Option<candid::types::Type> {
    use candid::types::internal::TypeInner;
    use candid::types::{Function, FuncMode};

    let sig = sig.trim();
    let args_start = sig.find('(')?;
    let args_end = find_matching_paren(sig, args_start)?;
    let args_str = &sig[args_start + 1..args_end];

    let rest = sig[args_end + 1..].trim();
    let rest = rest.strip_prefix("->")?;
    let rest = rest.trim();

    let rets_start = rest.find('(')?;
    let rets_end = find_matching_paren(rest, rets_start)?;
    let rets_str = &rest[rets_start + 1..rets_end];

    let mode_str = rest[rets_end + 1..].trim();
    let modes = match mode_str {
        "query" => vec![FuncMode::Query],
        "composite_query" => vec![FuncMode::CompositeQuery],
        "oneway" => vec![FuncMode::Oneway],
        _ => vec![],
    };

    let args = parse_type_list(args_str, type_defs, depth)?;
    let rets = parse_type_list(rets_str, type_defs, depth)?;

    Some(TypeInner::Func(Function { modes, args, rets }).into())
}

/// Strip the outer `record { ... }` or `variant { ... }` wrapper and return the inner content.
fn strip_compound_wrapper<'a>(type_str: &'a str, keyword: &str) -> Option<&'a str> {
    let trimmed = type_str.trim();
    if !trimmed.starts_with(keyword) {
        return None;
    }
    let rest = trimmed[keyword.len()..].trim();
    if rest.starts_with('{') && rest.ends_with('}') {
        Some(&rest[1..rest.len() - 1])
    } else {
        None
    }
}

const PY_KEYWORDS: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "async", "await",
    "break", "class", "continue", "def", "del", "elif", "else",
    "except", "finally", "for", "from", "global", "if", "import",
    "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise",
    "return", "try", "while", "with", "yield",
];

/// Strip trailing underscore from Python keyword-escaped field names.
/// E.g. "False_" → "False", "from_" → "from", "with__" → "with_",
/// but "my_field_" stays unchanged.
/// Rule: strip one _ if the base matches <keyword>_* (keyword + zero or more underscores).
fn strip_keyword_underscore(name: &str) -> &str {
    if name.ends_with('_') && name.len() > 1 {
        let base = &name[..name.len() - 1];
        for kw in PY_KEYWORDS {
            if base == *kw || (base.starts_with(kw) && base[kw.len()..].chars().all(|c| c == '_')) {
                return base;
            }
        }
    }
    name
}

/// Add trailing underscore to Python keywords for use as Python dict keys.
/// E.g. "False" → "False_", "from" → "from_", "with_" → "with__",
/// but "name" stays unchanged.
/// Rule: add _ if name matches <keyword>_* (keyword + zero or more underscores).
fn add_keyword_underscore(name: &str) -> String {
    for kw in PY_KEYWORDS {
        if name == *kw || (name.starts_with(kw) && name[kw.len()..].chars().all(|c| c == '_')) {
            return format!("{}_", name);
        }
    }
    name.to_string()
}

/// Convert a field name to a Candid Label.
/// Names matching `_N_` pattern or plain numeric names become numeric Label::Id(N).
/// Trailing underscores on Python keywords are stripped (e.g. "False_" → "False").
fn field_name_to_label(name: &str) -> candid::types::Label {
    if name.starts_with('_') && name.ends_with('_') && name.len() > 2 {
        if let Ok(id) = name[1..name.len() - 1].parse::<u32>() {
            return candid::types::Label::Id(id);
        }
    }
    // Also handle plain numeric field names (e.g. "0", "1")
    if let Ok(id) = name.parse::<u32>() {
        return candid::types::Label::Id(id);
    }
    let clean = strip_keyword_underscore(name);
    candid::types::Label::Named(clean.to_string())
}

/// Convert a Candid field name (already in Candid form) to a Label.
/// Unlike field_name_to_label, this does NOT strip keyword underscores because
/// the name has already been converted from Python form to Candid form.
fn candid_name_to_label(name: &str) -> candid::types::Label {
    if name.starts_with('_') && name.ends_with('_') && name.len() > 2 {
        if let Ok(id) = name[1..name.len() - 1].parse::<u32>() {
            return candid::types::Label::Id(id);
        }
    }
    if let Ok(id) = name.parse::<u32>() {
        return candid::types::Label::Id(id);
    }
    candid::types::Label::Named(name.to_string())
}

/// Check if a record type string represents a tuple (all fields are positional: _0_, _1_, ...).
fn is_tuple_record(fields: &[(String, String)]) -> bool {
    if fields.is_empty() {
        return false;
    }
    fields.iter().enumerate().all(|(i, (name, _))| {
        // Check _N_ pattern (e.g. _0_, _1_)
        let is_underscore = name.starts_with('_')
            && name.ends_with('_')
            && name.len() > 2
            && name[1..name.len() - 1].parse::<u32>().ok() == Some(i as u32);
        // Also check plain numeric field names (e.g. "0", "1")
        let is_plain_numeric = name.parse::<u32>().ok() == Some(i as u32);
        is_underscore || is_plain_numeric
    })
}

/// A record or variant type, parsed once: its fields in order, and by hash.
struct Compound {
    fields: Vec<(String, String)>,
    /// Field hash → (name, type); of two fields with one hash, the later.
    by_hash: HashMap<u32, (String, String)>,
    is_tuple: bool,
}

impl Compound {
    fn new(fields: Vec<(String, String)>) -> Self {
        let by_hash = fields
            .iter()
            .map(|(name, typ)| (candid_field_hash(name), (name.clone(), typ.clone())))
            .collect();
        let is_tuple = is_tuple_record(&fields);
        Compound { fields, by_hash, is_tuple }
    }
}

thread_local! {
    /// Record and variant types by their text. The same few come back for
    /// every value of a message, so each is parsed once.
    static COMPOUNDS: RefCell<HashMap<String, Rc<Compound>>> = RefCell::new(HashMap::new());
}

/// The fields of `type_str` when it is a `keyword { ... }` type.
fn compound_type(type_str: &str, keyword: &str) -> Option<Rc<Compound>> {
    let inner = strip_compound_wrapper(type_str, keyword)?;
    COMPOUNDS.with(|cache| {
        if let Some(parsed) = cache.borrow().get(type_str) {
            return Some(parsed.clone());
        }
        let parsed = Rc::new(Compound::new(parse_fields(inner)));
        cache.borrow_mut().insert(type_str.to_string(), parsed.clone());
        Some(parsed)
    })
}

/// Lookups by hash over TYPE_DEFS, for values that arrive without a type:
/// replies, extra arguments, values of another type than declared. Built
/// once, because going through every definition for each value made one
/// record cost as much as all of a canister's types.
///
/// "First" below is TYPE_DEFS' iteration order, as when each lookup went
/// through the definitions in turn.
struct TypeDefsIndex {
    /// Sorted field hashes → the first record definition with exactly those fields.
    records: HashMap<Vec<u32>, Rc<Compound>>,
    /// Case hash → the first variant definition with that case.
    variants: HashMap<u32, Rc<Compound>>,
    /// Field or case hash → its first name in the definitions, else in
    /// WELL_KNOWN_FIELD_NAMES.
    names: HashMap<u32, String>,
}

impl TypeDefsIndex {
    fn new(type_defs: &HashMap<String, String>) -> Self {
        let mut index = TypeDefsIndex { records: HashMap::new(), variants: HashMap::new(), names: HashMap::new() };
        for def in type_defs.values() {
            let def = def.trim();
            if let Some(record) = compound_type(def, "record") {
                for (name, _) in &record.fields {
                    index.names.entry(candid_field_hash(name)).or_insert_with(|| name.clone());
                }
                let mut hashes: Vec<u32> = record.fields.iter().map(|(name, _)| candid_field_hash(name)).collect();
                hashes.sort();
                index.records.entry(hashes).or_insert(record);
            }
            if let Some(variant) = compound_type(def, "variant") {
                for (name, _) in &variant.fields {
                    let hash = candid_field_hash(name);
                    index.names.entry(hash).or_insert_with(|| name.clone());
                    index.variants.entry(hash).or_insert_with(|| variant.clone());
                }
            }
        }
        for &name in WELL_KNOWN_FIELD_NAMES {
            index.names.entry(candid_field_hash(name)).or_insert_with(|| name.to_string());
        }
        index
    }

    /// The first record definition whose field hashes are `field_ids`.
    fn record_with_fields(&self, mut field_ids: Vec<u32>) -> Option<Rc<Compound>> {
        if field_ids.is_empty() {
            return None;
        }
        field_ids.sort();
        self.records.get(&field_ids).cloned()
    }
}

/// Build the lookups derived from TYPE_DEFS, so that queries find them.
///
/// A query keeps nothing it builds, so without this each query would build
/// them again until an update had run: about 35 M and 32 M instructions
/// with a realm's 729 type definitions.
pub fn build_type_lookups() {
    type_defs_index();
    candid_type_env();
}

/// The index of TYPE_DEFS, built on first use once TYPE_DEFS is set (it does
/// not change after canister start).
fn type_defs_index() -> Rc<TypeDefsIndex> {
    thread_local! {
        static INDEX: RefCell<Option<Rc<TypeDefsIndex>>> = RefCell::new(None);
    }
    INDEX.with(|cell| {
        if let Some(index) = cell.borrow().as_ref() {
            return index.clone();
        }
        let type_defs = unsafe { TYPE_DEFS.as_ref() };
        let index = Rc::new(TypeDefsIndex::new(type_defs.unwrap_or(&HashMap::new())));
        if type_defs.is_some() {
            *cell.borrow_mut() = Some(index.clone());
        }
        index
    })
}

/// Compute the Candid field-name hash (same algorithm as the candid crate).
fn candid_field_hash(name: &str) -> u32 {
    let mut hash: u32 = 0;
    for b in name.bytes() {
        hash = hash.wrapping_mul(223).wrapping_add(b as u32);
    }
    hash
}

/// Well-known IC management canister and common field/variant names.
/// These cover create_canister, canister_status, install_code, http_request, etc.
const WELL_KNOWN_FIELD_NAMES: &[&str] = &[
    // Management canister
    "canister_id", "controllers", "compute_allocation", "memory_allocation",
    "freezing_threshold", "settings", "mode", "wasm_module", "arg", "amount",
    "status", "module_hash", "memory_size", "cycles", "idle_cycles_burned_per_day",
    "sender_canister_version", "reserved_cycles", "reserved_cycles_limit",
    "install", "reinstall", "upgrade", "running", "stopping", "stopped",
    "query_stats", "num_calls_total", "num_instructions_total",
    "request_payload_bytes_total", "response_payload_bytes_total",
    // HTTP outcalls
    "url", "method", "headers", "body", "max_response_bytes", "transform",
    "name", "value", "function", "context",
    // Threshold ECDSA / Schnorr
    "public_key", "chain_code", "signature", "key_id", "curve",
    "derivation_path", "message_hash", "message",
    "secp256k1", "ed25519",
    // Bitcoin
    "network", "address", "min_confirmations", "utxos", "outpoint",
    "txid", "vout", "height", "block_hash", "tip_block_hash", "tip_height",
    "next_page", "satoshi", "mainnet", "testnet", "regtest",
    // Ledger
    "memo", "from", "to", "fee", "timestamp", "created_at_time",
    "e8s", "amount_e8s", "block_index",
    // Common
    "Ok", "Err", "err", "ok", "result", "data", "error", "code", "description",
    "id", "key", "token", "principal", "caller", "time", "source", "target",
];

// ─── Python → Candid conversion ─────────────────────────────────────────────

/// Convert a Python object to a candid::IDLValue based on the type string.
/// Supports named type references (resolved via TYPE_DEFS), records, variants,
/// tuples, opt, vec, and all primitive types.
fn python_to_idl_value(
    obj: &basilisk_cpython::PyObjectRef,
    candid_type: &str,
) -> Result<candid::IDLValue, String> {
    let type_defs = unsafe { TYPE_DEFS.as_ref() };
    let empty_map = HashMap::new();
    let type_defs = type_defs.unwrap_or(&empty_map);

    python_to_idl_value_inner(obj, candid_type, type_defs)
}

fn python_to_idl_value_inner(
    obj: &basilisk_cpython::PyObjectRef,
    candid_type: &str,
    type_defs: &HashMap<String, String>,
) -> Result<candid::IDLValue, String> {
    // First resolve named type references
    let resolved = resolve_type(candid_type, type_defs);

    // Check for record { ... }
    if let Some(record) = compound_type(resolved, "record") {
        if record.is_tuple {
            // Python tuple → positional Candid record
            return python_tuple_to_record(obj, &record.fields, type_defs);
        } else {
            // Python dict → named Candid record
            return python_dict_to_record(obj, &record.fields, type_defs);
        }
    }

    // Check for variant { ... }
    if let Some(variant_type) = compound_type(resolved, "variant") {
        let result = python_dict_to_variant(obj, &variant_type.fields, type_defs);
        if result.is_err() {
            return Err(format!("{} [candid_type='{}', resolved='{}', type {}]",
                result.unwrap_err(), candid_type, resolved, obj.type_name()));
        }
        return result;
    }

    // Primitive and compound types
    match resolved {
        "" | "null" => Ok(candid::IDLValue::Null),
        "bool" => Ok(candid::IDLValue::Bool(obj.extract_bool().map_err(|e| e.to_rust_err_string())?)),
        "text" => {
            let s = obj.extract_str().map_err(text_error)?;
            Ok(candid::IDLValue::Text(s))
        }
        "nat" => {
            let s = obj.str_repr().map_err(|e| e.to_rust_err_string())?;
            let n: num_bigint::BigUint =
                s.parse().map_err(|e| format!("parse nat: {}", e))?;
            Ok(candid::IDLValue::Nat(candid::Nat(n)))
        }
        "int" => {
            let s = obj.str_repr().map_err(|e| e.to_rust_err_string())?;
            let n: num_bigint::BigInt =
                s.parse().map_err(|e| format!("parse int: {}", e))?;
            Ok(candid::IDLValue::Int(candid::Int(n)))
        }
        "nat8" => {
            let v = obj.extract_u64().map_err(|e| e.to_rust_err_string())?;
            Ok(candid::IDLValue::Nat8(in_range(v, "nat8")?))
        }
        "nat16" => {
            let v = obj.extract_u64().map_err(|e| e.to_rust_err_string())?;
            Ok(candid::IDLValue::Nat16(in_range(v, "nat16")?))
        }
        "nat32" => {
            let v = obj.extract_u64().map_err(|e| e.to_rust_err_string())?;
            Ok(candid::IDLValue::Nat32(in_range(v, "nat32")?))
        }
        "nat64" => {
            let v = obj.extract_u64().map_err(|e| e.to_rust_err_string())?;
            Ok(candid::IDLValue::Nat64(v))
        }
        "int8" => {
            let v = obj.extract_i64().map_err(|e| e.to_rust_err_string())?;
            Ok(candid::IDLValue::Int8(in_range(v, "int8")?))
        }
        "int16" => {
            let v = obj.extract_i64().map_err(|e| e.to_rust_err_string())?;
            Ok(candid::IDLValue::Int16(in_range(v, "int16")?))
        }
        "int32" => {
            let v = obj.extract_i64().map_err(|e| e.to_rust_err_string())?;
            Ok(candid::IDLValue::Int32(in_range(v, "int32")?))
        }
        "int64" => {
            let v = obj.extract_i64().map_err(|e| e.to_rust_err_string())?;
            Ok(candid::IDLValue::Int64(v))
        }
        "float32" => {
            let v = obj.extract_f64().map_err(|e| e.to_rust_err_string())?;
            Ok(candid::IDLValue::Float32(v as f32))
        }
        "float64" => {
            let v = obj.extract_f64().map_err(|e| e.to_rust_err_string())?;
            Ok(candid::IDLValue::Float64(v))
        }
        "blob" => {
            let bytes = obj.extract_bytes().map_err(|e| e.to_rust_err_string())?;
            Ok(candid::IDLValue::Blob(bytes))
        }
        "principal" => {
            let to_str = obj.get_attr("to_str").map_err(|e| e.to_rust_err_string())?;
            let args = basilisk_cpython::PyTuple::empty()
                .map_err(|e| e.to_rust_err_string())?;
            let result = to_str
                .call(&args.into_object(), None)
                .map_err(|e| e.to_rust_err_string())?;
            let text = result.extract_str().map_err(text_error)?;
            let p = candid::Principal::from_text(&text)
                .map_err(|e| format!("invalid principal: {}", e))?;
            Ok(candid::IDLValue::Principal(p))
        }
        "empty" => Ok(candid::IDLValue::Null),
        "reserved" => Ok(candid::IDLValue::Reserved),
        other if other.starts_with("func ") => {
            // Func type: Python tuple (Principal, method_name_str)
            unsafe {
                let len = basilisk_cpython::ffi::PySequence_Length(obj.as_ptr());
                if len < 0 {
                    return Err(format!("func value must be a 2-tuple (principal, method): {}", python_error()));
                }
                if len != 2 {
                    return Err(format!("func value must be a 2-tuple (principal, method), got length {}", len));
                }
                let principal_obj = basilisk_cpython::ffi::PySequence_GetItem(obj.as_ptr(), 0);
                if principal_obj.is_null() {
                    return Err(format!("func principal: {}", python_error()));
                }
                let principal_py = basilisk_cpython::PyObjectRef::from_owned(principal_obj)
                    .ok_or_else(|| "func: null principal obj".to_string())?;
                let to_str = principal_py.get_attr("to_str").map_err(|e| e.to_rust_err_string())?;
                let empty_args = basilisk_cpython::PyTuple::empty().map_err(|e| e.to_rust_err_string())?;
                let principal_text = to_str.call(&empty_args.into_object(), None)
                    .map_err(|e| e.to_rust_err_string())?;
                let text = principal_text.extract_str().map_err(text_error)?;
                let p = candid::Principal::from_text(&text)
                    .map_err(|e| format!("func principal: {}", e))?;

                let method_obj = basilisk_cpython::ffi::PySequence_GetItem(obj.as_ptr(), 1);
                if method_obj.is_null() {
                    return Err(format!("func method name: {}", python_error()));
                }
                let method_py = basilisk_cpython::PyObjectRef::from_owned(method_obj)
                    .ok_or_else(|| "func: null method obj".to_string())?;
                let method_name = method_py.extract_str().map_err(text_error)?;

                Ok(candid::IDLValue::Func(p, method_name))
            }
        }
        other if other.starts_with("opt ") => {
            if obj.is_none() {
                Ok(candid::IDLValue::None)
            } else {
                let inner_type = &other[4..];
                let inner = python_to_idl_value_inner(obj, inner_type, type_defs)?;
                Ok(candid::IDLValue::Opt(Box::new(inner)))
            }
        }
        other if other.starts_with("vec ") => {
            let inner_type = &other[4..];
            unsafe {
                let len = basilisk_cpython::ffi::PySequence_Length(obj.as_ptr());
                if len < 0 {
                    return Err(format!("not a sequence: {}", python_error()));
                }
                let mut items = Vec::with_capacity(len as usize);
                for i in 0..len {
                    let item = basilisk_cpython::ffi::PySequence_GetItem(obj.as_ptr(), i);
                    if item.is_null() {
                        return Err(format!("item {}: {}", i, python_error()));
                    }
                    let py_obj = basilisk_cpython::PyObjectRef::from_owned(item)
                        .ok_or_else(|| "null item".to_string())?;
                    items.push(python_to_idl_value_inner(&py_obj, inner_type, type_defs)?);
                }
                Ok(candid::IDLValue::Vec(items))
            }
        }
        other if other.starts_with("service ") => {
            // Service type: extract principal text.
            // Order matters: Service.__getattr__ intercepts non-underscore names (returns
            // _ServiceMethodProxy), so we must check _principal/canister_id BEFORE to_str.
            let text = if let Ok(principal_attr) = obj.get_attr("_principal") {
                // Template Service class stores principal as self._principal
                let to_str = principal_attr.get_attr("to_str")
                    .map_err(|e| e.to_rust_err_string())?;
                let empty_args = basilisk_cpython::PyTuple::empty()
                    .map_err(|e| e.to_rust_err_string())?;
                let result = to_str.call(&empty_args.into_object(), None)
                    .map_err(|e| e.to_rust_err_string())?;
                result.extract_str().map_err(text_error)?
            } else if let Ok(canister_id_attr) = obj.get_attr("canister_id") {
                // Preamble fallback Service class stores principal as self.canister_id
                let to_str = canister_id_attr.get_attr("to_str")
                    .map_err(|e| format!("service.canister_id has no to_str: {}", e.to_rust_err_string()))?;
                let empty_args = basilisk_cpython::PyTuple::empty()
                    .map_err(|e| e.to_rust_err_string())?;
                let result = to_str.call(&empty_args.into_object(), None)
                    .map_err(|e| e.to_rust_err_string())?;
                result.extract_str().map_err(text_error)?
            } else {
                // Fallback: raw Principal (has to_str) or plain string
                if let Ok(to_str) = obj.get_attr("to_str") {
                    let empty_args = basilisk_cpython::PyTuple::empty()
                        .map_err(|e| e.to_rust_err_string())?;
                    let result = to_str.call(&empty_args.into_object(), None)
                        .map_err(|e| e.to_rust_err_string())?;
                    result.extract_str().map_err(text_error)?
                } else {
                    obj.extract_str().map_err(|e| {
                        format!("service: expected Service/Principal or string, got: {}", e.to_rust_err_string())
                    })?
                }
            };
            let p = candid::Principal::from_text(&text)
                .map_err(|e| format!("service principal: {}", e))?;
            Ok(candid::IDLValue::Service(p))
        }
        _ => {
            // Fallback: try str_repr for display, then extract_str for actual string
            let s = obj.extract_str().map_err(|e| {
                format!("Cannot convert Python object to Candid type '{}': {}", resolved, e.to_rust_err_string())
            })?;
            Ok(candid::IDLValue::Text(s))
        }
    }
}

/// Why a value could not be read as text, without quoting it (a Unicode
/// error names the character it failed on).
fn text_error(e: basilisk_cpython::PyError) -> String {
    if e.type_name == "TypeError" {
        e.to_rust_err_string()
    } else {
        format!("{}: text that is not UTF-8", e.type_name)
    }
}

/// Narrow an extracted int to a Candid type, refusing what does not fit.
fn in_range<T: TryFrom<V>, V: core::fmt::Display + Copy>(value: V, candid_type: &str) -> Result<T, String> {
    T::try_from(value).map_err(|_| format!("int out of range for {}", candid_type))
}

/// Convert a Python dict to a Candid Record.
fn python_dict_to_record(
    obj: &basilisk_cpython::PyObjectRef,
    fields: &[(String, String)],
    type_defs: &HashMap<String, String>,
) -> Result<candid::IDLValue, String> {
    let mut idl_fields = Vec::with_capacity(fields.len());

    for (field_name, field_type) in fields {
        // Try the Candid field name first, then the Python keyword-escaped version
        let py_key = add_keyword_underscore(field_name);
        let key = basilisk_cpython::PyObjectRef::from_str(&py_key)
            .map_err(|e| e.to_rust_err_string())?;
        let value = unsafe {
            let item = basilisk_cpython::ffi::PyObject_GetItem(obj.as_ptr(), key.as_ptr());
            if item.is_null() {
                basilisk_cpython::ffi::PyErr_Clear();
                // Fallback: try the original Candid field name
                let key2 = basilisk_cpython::PyObjectRef::from_str(field_name)
                    .map_err(|e| e.to_rust_err_string())?;
                let item2 = basilisk_cpython::ffi::PyObject_GetItem(obj.as_ptr(), key2.as_ptr());
                if item2.is_null() {
                    basilisk_cpython::ffi::PyErr_Clear();
                    return Err(format!("Record field '{}' not found in Python dict", field_name));
                }
                basilisk_cpython::PyObjectRef::from_owned(item2)
                    .ok_or_else(|| format!("null value for field '{}'", field_name))?
            } else {
                basilisk_cpython::PyObjectRef::from_owned(item)
                    .ok_or_else(|| format!("null value for field '{}'", field_name))?
            }
        };

        let idl_val = python_to_idl_value_inner(&value, field_type, type_defs)?;
        idl_fields.push(candid::types::value::IDLField {
            id: candid_name_to_label(field_name),
            val: idl_val,
        });
    }

    // Sort fields by label hash as required by Candid
    idl_fields.sort_by(|a, b| a.id.get_id().cmp(&b.id.get_id()));
    Ok(candid::IDLValue::Record(idl_fields))
}

/// Convert a Python tuple to a positional Candid Record (tuple encoding).
fn python_tuple_to_record(
    obj: &basilisk_cpython::PyObjectRef,
    fields: &[(String, String)],
    type_defs: &HashMap<String, String>,
) -> Result<candid::IDLValue, String> {
    let mut idl_fields = Vec::with_capacity(fields.len());

    for (i, (_field_name, field_type)) in fields.iter().enumerate() {
        let value = unsafe {
            let item = basilisk_cpython::ffi::PySequence_GetItem(
                obj.as_ptr(),
                i as basilisk_cpython::ffi::Py_ssize_t,
            );
            if item.is_null() {
                basilisk_cpython::ffi::PyErr_Clear();
                return Err(format!(
                    "Tuple element {} not found (expected {} elements)",
                    i,
                    fields.len()
                ));
            }
            basilisk_cpython::PyObjectRef::from_owned(item)
                .ok_or_else(|| format!("null tuple element {}", i))?
        };

        let idl_val = python_to_idl_value_inner(&value, field_type, type_defs)?;
        idl_fields.push(candid::types::value::IDLField {
            id: candid::types::Label::Id(i as u32),
            val: idl_val,
        });
    }

    Ok(candid::IDLValue::Record(idl_fields))
}

/// Convert a Python dict (single key) to a Candid Variant.
fn python_dict_to_variant(
    obj: &basilisk_cpython::PyObjectRef,
    cases: &[(String, String)],
    type_defs: &HashMap<String, String>,
) -> Result<candid::IDLValue, String> {
    // Get the keys of the dict to find which variant case is active
    let keys = unsafe {
        let keys_obj = basilisk_cpython::ffi::PyDict_Keys(obj.as_ptr());
        if keys_obj.is_null() {
            basilisk_cpython::ffi::PyErr_Clear();
            let case_names: Vec<&str> = cases.iter().map(|(n,_)| n.as_str()).collect();
            return Err(format!("Variant value is not a dict ({}, cases={:?})", obj.type_name(), case_names));
        }
        let len = basilisk_cpython::ffi::PyList_Size(keys_obj);
        if len != 1 {
            basilisk_cpython::ffi::Py_DecRef(keys_obj);
            return Err(format!(
                "Variant dict should have exactly 1 key, got {}",
                len
            ));
        }
        let key = basilisk_cpython::ffi::PyList_GetItem(keys_obj, 0); // borrowed ref
        let key_str = match basilisk_cpython::PyObjectRef::from_borrowed(key) {
            Some(key_obj) => key_obj.extract_str().map_err(|e| e.to_rust_err_string()),
            None => Err("null variant key".to_string()),
        };
        basilisk_cpython::ffi::Py_DecRef(keys_obj);
        key_str?
    };

    // Find the matching case and its type
    // Strip keyword underscore from Python key (e.g. "False_" -> "False")
    let clean_key = strip_keyword_underscore(&keys);
    let (case_idx, case_type) = cases
        .iter()
        .enumerate()
        .find(|(_, (name, _))| *name == clean_key || *name == keys)
        .map(|(i, (_, t))| (i, t.as_str()))
        .ok_or_else(|| {
            let case_names: Vec<&str> = cases.iter().map(|(n, _)| n.as_str()).collect();
            format!("Variant case is not one of {:?}", case_names)
        })?;

    // Get the value for this case
    let key = basilisk_cpython::PyObjectRef::from_str(&keys)
        .map_err(|e| e.to_rust_err_string())?;
    let value = unsafe {
        let item = basilisk_cpython::ffi::PyObject_GetItem(obj.as_ptr(), key.as_ptr());
        if item.is_null() {
            basilisk_cpython::ffi::PyErr_Clear();
            return Err(format!("Variant value for '{}' is null", keys));
        }
        basilisk_cpython::PyObjectRef::from_owned(item)
            .ok_or_else(|| "null variant value".to_string())?
    };

    let idl_val = if value.is_none() && case_type == "null" {
        candid::IDLValue::Null
    } else {
        python_to_idl_value_inner(&value, case_type, type_defs)?
    };

    let field = candid::types::value::IDLField {
        id: candid_name_to_label(&clean_key),
        val: idl_val,
    };

    Ok(candid::IDLValue::Variant(candid::types::value::VariantValue(Box::new(field), 0u64)))
}
