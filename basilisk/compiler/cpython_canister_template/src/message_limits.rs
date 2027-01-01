//! Asks message_limits.py whether a message may run, and tells it what each call costs.

use basilisk_cpython::{PyObjectRef, PyTuple};
use ic_cdk::api::call::{CallResult, RejectionCode};
use std::{future::Future, task::Poll};

#[link(wasm_import_module = "ic0")]
extern "C" {
    fn cost_create_canister(dst: u32);
}

/// The call that runs now; None for a query.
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

/// A call whose end is told to message_limits.py. Dropped before its end, it has crashed.
pub struct Running(Option<PyObjectRef>);

impl Running {
    pub fn new(call: PyObjectRef) -> Self {
        Running(Some(call))
    }

    /// What the canister does by itself, or a timer that the call `parent` set.
    pub fn own_work(parent: &PyObjectRef, timer: bool) -> Self {
        Running::new(ask("own_work", vec![parent.clone(), PyObjectRef::from_bool(timer)]))
    }

    pub fn call(&self) -> Option<PyObjectRef> {
        self.0.clone()
    }

    pub fn wait(self) -> Self {
        tell(&self.0, "wait", vec![]);
        self
    }

    pub fn end(mut self) {
        tell(&self.0.take(), "end", vec![PyObjectRef::from_bool(false)]);
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        tell(&self.0.take(), "end", vec![PyObjectRef::from_bool(true)]);
    }
}

fn balance() -> u128 {
    ic_cdk::api::canister_balance128()
}

/// The price of a new canister, which grows with the subnet: 500 billion cycles on one of 13 nodes.
fn new_canister() -> u128 {
    let mut cost = [0u8; 16];
    unsafe { cost_create_canister(cost.as_mut_ptr() as u32) };
    u128::from_le_bytes(cost)
}

/// Fees in cycles of a 13-node subnet, as this subnet charges them.
fn here(fees: usize) -> u128 {
    fees as u128 * new_canister() / 500_000_000_000
}

fn checked(result: Result<PyObjectRef, basilisk_cpython::PyError>) -> PyObjectRef {
    result.unwrap_or_else(|e| ic_cdk::trap(&format!("basilisk.message_limits: {}", e.to_rust_err_string())))
}

fn int(value: u128) -> PyObjectRef {
    checked(PyObjectRef::from_u64(value as u64))
}

fn invoke(target: &PyObjectRef, name: &str, args: Vec<PyObjectRef>) -> PyObjectRef {
    let args = checked(PyTuple::new(args).map(|t| t.into_object()));
    checked(checked(target.get_attr(name)).call(&args, None))
}

fn ask(function: &str, args: Vec<PyObjectRef>) -> PyObjectRef {
    let interpreter = unsafe { crate::INTERPRETER_OPTION.as_ref() }
        .unwrap_or_else(|| ic_cdk::trap("SystemError: missing python interpreter"));
    invoke(&checked(interpreter.get_global("_basilisk_limits")), function, args)
}

fn tell(call: &Option<PyObjectRef>, what: &str, args: Vec<PyObjectRef>) {
    if let Some(call) = call {
        invoke(call, what, args);
    }
}

fn message(method: &str) -> Vec<PyObjectRef> {
    vec![checked(PyObjectRef::from_str(method)), int(ic_cdk::api::call::arg_data_raw_size() as u128)]
}

/// Whether the arguments are needed to decide, or why the message is refused without them. `entering` is false in
/// inspect_message.
pub fn read_arguments(method: &str, entering: bool) -> Result<bool, String> {
    let mut all = message(method);
    all.push(PyObjectRef::from_bool(entering));
    let answer = ask("read_arguments", all);
    answer.extract_str().map_or_else(|_| Ok(answer.is_true()), Err)
}

/// The call to count on, or why it is refused. Counts are kept in an update only.
pub fn admit(method: &str, args: PyObjectRef, update: bool) -> Result<PyObjectRef, String> {
    let mut all = message(method);
    all.push(args);
    if update {
        all.extend([int(balance() + unsafe { HELD }), int(new_canister())]);
    }
    let answer = ask("admit", all);
    answer.extract_str().map_or_else(|_| Ok(answer), Err)
}

pub fn refuse(reason: &str) {
    ask("refused", message("").split_off(1));
    ic_cdk::api::call::reject(reason);
}

/// Whether the next crash has to be charged to who causes it.
pub fn is_careful(call: &PyObjectRef) -> bool {
    checked(call.get_attr("careful")).is_true()
}

pub fn current() -> PyObjectRef {
    unsafe { CURRENT_CALL.clone() }.unwrap_or_else(PyObjectRef::none)
}

fn charge(call: &Option<PyObjectRef>, cycles: i128) {
    tell(call, "charge", vec![checked(PyObjectRef::from_i64(cycles as i64))]);
}

fn sending(method: &str, args: &[u8], payment: u128) -> u128 {
    here(260_000 + 1_000 * (method.len() + args.len())) + payment
}

/// Makes a call to another canister and counts it: first what it costs to send, then the answer and what came back.
pub async fn call_raw(
    call: &Option<PyObjectRef>,
    id: candid::Principal,
    method: &str,
    args: &[u8],
    payment: u64,
) -> CallResult<Vec<u8>> {
    if call.is_none() {
        return ic_cdk::api::call::call_raw(id, method, args, payment).await;
    }
    let before = balance();
    let mut answer = Box::pin(ic_cdk::api::call::call_raw(id, method, args, payment));
    if let Poll::Ready(failed) = std::future::poll_fn(|cx| Poll::Ready(answer.as_mut().poll(cx))).await {
        return failed;
    }
    let cost = sending(method, args, payment as u128);
    let held = Held((before - balance()).saturating_sub(cost));
    unsafe { HELD += held.0 };
    charge(call, cost as i128);
    tell(call, "wait", vec![]);
    let result = answer.await;
    drop(held);
    let answered = here(5_400_000 + 1_000 * result.as_ref().map_or(0, |bytes| bytes.len()));
    charge(call, answered as i128 - ic_cdk::api::call::msg_cycles_refunded128() as i128);
    result
}

/// Calls a method that does not exist: what was counted so far stays, whatever happens after the answer. Tells
/// whether the method may still run.
pub async fn save_counts(call: &PyObjectRef, args: &PyObjectRef) -> bool {
    let encoded = ic_cdk::api::call::arg_data_raw();
    let _ = call_raw(&Some(call.clone()), ic_cdk::id(), "", &[], 0).await;
    invoke(call, "start", vec![args.clone(), checked(PyObjectRef::from_bytes(&encoded))]).is_true()
}

/// The message's arguments, which the system forgets once a call has waited.
pub fn arguments() -> Vec<u8> {
    let kept = unsafe { CURRENT_CALL.as_ref() }.and_then(|call| call.get_attr("arguments").ok()?.extract_bytes().ok());
    kept.unwrap_or_else(ic_cdk::api::call::arg_data_raw)
}

pub fn notify_raw(id: candid::Principal, method: &str, args: &[u8], payment: u128) -> Result<(), RejectionCode> {
    ic_cdk::api::call::notify_raw(id, method, args, payment)?;
    charge(unsafe { &CURRENT_CALL }, (sending(method, args, payment) + here(5_400_000)) as i128);
    Ok(())
}
