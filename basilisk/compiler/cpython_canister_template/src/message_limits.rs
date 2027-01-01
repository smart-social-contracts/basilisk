use basilisk_cpython::{PyObjectRef, PyTuple};
use ic_cdk::api::call::{CallResult, RejectionCode};
use std::{future::Future, task::Poll};

#[link(wasm_import_module = "ic0")]
extern "C" {
    fn cost_create_canister(dst: u32);
    fn cost_call(method_name_size: u64, payload_size: u64, dst: u32);
}

pub static mut CURRENT_CALL: Option<PyObjectRef> = None;

/// Cycles the system holds back for the answers to open calls.
static mut HELD: u128 = 0;

static mut SETTLING: bool = false;

struct Held(u128);

impl Drop for Held {
    fn drop(&mut self) {
        unsafe { HELD -= self.0 };
    }
}

pub struct Running(Option<PyObjectRef>);

impl Running {
    pub fn new(call: PyObjectRef) -> Self {
        Running(Some(call))
    }

    pub fn own_work(parent: &PyObjectRef, timer: bool) -> Self {
        Running::new(ask("own_work", vec![parent.clone(), PyObjectRef::from_bool(timer)]))
    }

    pub fn call(&self) -> Option<PyObjectRef> {
        self.0.clone()
    }

    pub fn has_limit(&self) -> bool {
        self.0.as_ref().is_some_and(has_limit)
    }

    pub fn tell(&self, what: &str) {
        tell(&self.0, what, vec![]);
    }

    pub fn end(mut self) {
        self.finish(false);
    }

    fn finish(&mut self, crashed: bool) {
        if let Some(call) = self.0.take() {
            if invoke(&call, "end", vec![PyObjectRef::from_bool(crashed), int(balance())]).is_true() {
                settle_soon();
            }
        }
    }
}

/// The call has crashed, or its timer was cleared.
impl Drop for Running {
    fn drop(&mut self) {
        self.finish(true);
    }
}

fn settle_soon() {
    if unsafe { std::mem::replace(&mut SETTLING, true) } {
        return;
    }
    ic_cdk_timers::set_timer(std::time::Duration::from_secs(1), || {
        unsafe { SETTLING = false };
        let own = held("<ic-cdk internal> timer_executor".len(), 15);
        if !ask("settle", vec![int(balance() + own), int(ic_cdk::api::time() as u128)]).is_true() {
            settle_soon();
        }
    });
}

fn balance() -> u128 {
    ic_cdk::api::canister_balance128() + unsafe { HELD }
}

fn cost(ask_system: impl FnOnce(u32)) -> u128 {
    let mut cost = [0u8; 16];
    ask_system(cost.as_mut_ptr() as u32);
    u128::from_le_bytes(cost)
}

fn new_canister() -> u128 {
    cost(|dst| unsafe { cost_create_canister(dst) })
}

fn here(fees: usize) -> u128 {
    fees as u128 * new_canister() / 500_000_000_000
}

fn sending(method: usize, args: usize) -> u128 {
    here(260_000 + 1_000 * (method + args))
}

fn held(method: usize, args: usize) -> u128 {
    cost(|dst| unsafe { cost_call(method as u64, args as u64, dst) }).saturating_sub(sending(method, args))
}

fn checked<T>(result: Result<T, basilisk_cpython::PyError>) -> T {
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

pub fn read_arguments(method: &str) -> Result<usize, String> {
    let answer = ask("read_arguments", message(method));
    answer.extract_str().map_or_else(|_| Ok(checked(answer.extract_u64()) as usize), Err)
}

pub fn admit(method: &str, args: PyObjectRef) -> Result<PyObjectRef, String> {
    let mut all = message(method);
    all.extend([args, int(balance()), int(new_canister())]);
    let answer = ask("admit", all);
    answer.extract_str().map_or_else(|_| Ok(answer), Err)
}

pub fn refuse(reason: &str) {
    ask("refused", message("").split_off(1));
    ic_cdk::api::call::reject(reason);
}

pub fn has_limit(call: &PyObjectRef) -> bool {
    !checked(call.get_attr("who")).is_none()
}

pub fn current() -> PyObjectRef {
    unsafe { CURRENT_CALL.clone() }.unwrap_or_else(PyObjectRef::none)
}

fn charge(call: &Option<PyObjectRef>, cycles: i128) {
    tell(call, "charge", vec![checked(PyObjectRef::from_i64(cycles as i64))]);
}

pub async fn call_raw(
    call: &Option<PyObjectRef>,
    id: candid::Principal,
    method: &str,
    args: &[u8],
    payment: u64,
) -> CallResult<Vec<u8>> {
    let mut answer = Box::pin(ic_cdk::api::call::call_raw(id, method, args, payment));
    if call.is_none() {
        return answer.await;
    }
    if let Poll::Ready(failed) = std::future::poll_fn(|cx| Poll::Ready(answer.as_mut().poll(cx))).await {
        return failed;
    }
    let held = Held(held(method.len(), args.len()));
    unsafe { HELD += held.0 };
    charge(call, (sending(method.len(), args.len()) + payment as u128) as i128);
    if id != ic_cdk::id() || !method.is_empty() {
        tell(call, "wait", vec![]);
    }
    let result = answer.await;
    drop(held);
    let answered = here(5_400_000 + 1_000 * result.as_ref().map_or(0, |bytes| bytes.len()));
    charge(call, answered as i128 - ic_cdk::api::call::msg_cycles_refunded128() as i128);
    result
}

/// Calls a method that does not exist: what was counted so far stays, whatever happens after the answer.
pub async fn save_counts(call: &Option<PyObjectRef>) -> bool {
    !matches!(call_raw(call, ic_cdk::id(), "", &[], 0).await, Err((RejectionCode::SysTransient, _)))
}

pub async fn start(call: &PyObjectRef, args: PyObjectRef, encoded: &[u8]) -> Result<(), String> {
    if !save_counts(&Some(call.clone())).await {
        return Err("Too many calls at once. Try again in a moment.".into());
    }
    let refusal = invoke(call, "start", vec![args, checked(PyObjectRef::from_bytes(encoded)), int(balance())]);
    checked(refusal.extract_str().map(|why| if why.is_empty() { Ok(()) } else { Err(why) }))
}

/// The message's arguments, which the system forgets once a call has waited.
pub fn arguments() -> Vec<u8> {
    let kept = unsafe { CURRENT_CALL.as_ref() }.and_then(|call| call.get_attr("arguments").ok()?.extract_bytes().ok());
    kept.unwrap_or_else(ic_cdk::api::call::arg_data_raw)
}

pub fn notify_raw(id: candid::Principal, method: &str, args: &[u8], payment: u128) -> Result<(), RejectionCode> {
    ic_cdk::api::call::notify_raw(id, method, args, payment)?;
    charge(unsafe { &CURRENT_CALL }, (sending(method.len(), args.len()) + payment + here(5_400_000)) as i128);
    Ok(())
}
