//! Asks message_limits.py whether a message may run, and tells it what each call costs.

use basilisk_cpython::{PyObjectRef, PyTuple};
use std::{future::Future, task::Poll};

/// The call that runs now; None for what the canister does by itself.
pub static mut CURRENT_CALL: Option<PyObjectRef> = None;

/// Cycles the system holds back for the answers to open calls.
static mut HELD: u128 = 0;

/// Releases its part of HELD when the answer arrives, and also when the callback traps: ic-cdk then drops the future.
struct Held(u128);

impl Drop for Held {
    fn drop(&mut self) {
        unsafe { HELD -= self.0 };
    }
}

fn balance() -> u128 {
    ic_cdk::api::canister_balance128()
}

fn checked(result: Result<PyObjectRef, basilisk_cpython::PyError>) -> PyObjectRef {
    result.unwrap_or_else(|e| ic_cdk::trap(&format!("basilisk.message_limits: {}", e.to_rust_err_string())))
}

fn ask(function: &str, args: Vec<PyObjectRef>) -> PyObjectRef {
    let interpreter = unsafe { crate::INTERPRETER_OPTION.as_ref() }
        .unwrap_or_else(|| ic_cdk::trap("SystemError: missing python interpreter"));
    let limits = checked(interpreter.get_global("_basilisk_limits"));
    checked(checked(limits.get_attr(function)).call(&checked(PyTuple::new(args).map(|t| t.into_object())), None))
}

fn message(method: &str) -> Vec<PyObjectRef> {
    let size = ic_cdk::api::call::arg_data_raw_size() as u64;
    vec![checked(PyObjectRef::from_str(method)), checked(PyObjectRef::from_u64(size))]
}

/// Whether the arguments are needed to decide, or why the message is refused without them.
pub fn read_arguments(method: &str) -> Result<bool, String> {
    let answer = ask("read_arguments", message(method));
    answer.extract_str().map_or_else(|_| Ok(answer.is_true()), Err)
}

/// The call to count on, or why it is refused. `entering` is false in inspect_message, where nothing is kept.
pub fn admit(method: &str, args: PyObjectRef, entering: bool) -> Result<PyObjectRef, String> {
    let mut all = message(method);
    all.push(args);
    if entering {
        all.push(checked(PyObjectRef::from_u64((balance() + unsafe { HELD }) as u64)));
    }
    let answer = ask("admit", all);
    answer.extract_str().map_or_else(|_| Ok(answer), Err)
}

pub fn current() -> PyObjectRef {
    unsafe { CURRENT_CALL.clone() }.unwrap_or_else(PyObjectRef::none)
}

pub fn timer(parent: &PyObjectRef) -> PyObjectRef {
    ask("timer", vec![parent.clone()])
}

pub fn charge(call: &Option<PyObjectRef>, cycles: i128) {
    if let Some(call) = call {
        checked(call.call_method_one_arg("charge", &checked(PyObjectRef::from_i64(cycles as i64))));
    }
}

/// Makes a call to another canister and counts it: first what it costs to send, then the answer and what came back.
pub async fn call_raw(
    call: &Option<PyObjectRef>,
    id: candid::Principal,
    method: &str,
    args: &[u8],
    payment: u64,
) -> ic_cdk::api::call::CallResult<Vec<u8>> {
    let before = balance();
    let mut answer = Box::pin(ic_cdk::api::call::call_raw(id, method, args, payment));
    let sent = std::future::poll_fn(|cx| Poll::Ready(answer.as_mut().poll(cx))).await;
    if call.is_none() {
        return match sent {
            Poll::Ready(failed) => failed,
            Poll::Pending => answer.await,
        };
    }
    if let Poll::Ready(failed) = sent {
        return failed;
    }
    let cost = 260_000 + 1_000 * (method.len() + args.len()) as u128 + payment as u128;
    let held = Held((before - balance()).saturating_sub(cost));
    unsafe { HELD += held.0 };
    charge(call, cost as i128);
    let result = answer.await;
    drop(held);
    let size = result.as_ref().map_or(0, |bytes| bytes.len()) as i128;
    charge(call, 5_400_000 + 1_000 * size - ic_cdk::api::call::msg_cycles_refunded128() as i128);
    result
}
