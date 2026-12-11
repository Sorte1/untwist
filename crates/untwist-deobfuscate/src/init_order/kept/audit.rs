#[cfg(feature = "test-hooks")]
use std::cell::Cell;
#[cfg(feature = "test-hooks")]
use std::sync::atomic::AtomicU64;
use std::sync::atomic::{AtomicU8, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;

use oxc_ast::ast::Program;
use oxc_semantic::Scoping;

use super::super::{try_scan_init_order, InitOrder};

#[cfg(not(target_arch = "wasm32"))]
const AUDIT_VAR: &str = "UNTWIST_ORDER_AUDIT";

const FROM_ENV: u8 = 0;
const FORCED_ON: u8 = 1;
const FORCED_OFF: u8 = 2;

static FORCED: AtomicU8 = AtomicU8::new(FROM_ENV);

#[cfg(feature = "test-hooks")]
static REUSES: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "test-hooks")]
thread_local! {
    static STALE: Cell<bool> = const { Cell::new(false) };
}

#[cfg(not(target_arch = "wasm32"))]
fn from_env() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var(AUDIT_VAR).is_ok_and(|value| !value.is_empty() && value != "0")
    })
}

#[cfg(target_arch = "wasm32")]
fn auditing() -> bool {
    false
}

#[cfg(not(target_arch = "wasm32"))]
fn auditing() -> bool {
    match FORCED.load(Ordering::Relaxed) {
        FORCED_ON => true,
        FORCED_OFF => false,
        _ => from_env(),
    }
}

#[doc(hidden)]
pub fn audit_orders_for_tests(on: bool) {
    let forced = if on { FORCED_ON } else { FORCED_OFF };
    FORCED.store(forced, Ordering::SeqCst);
}

#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn order_reuses_for_tests() -> u64 {
    REUSES.load(Ordering::SeqCst)
}

#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn stale_order_marks_for_tests(on: bool) {
    STALE.with(|stale| stale.set(on));
}

#[cfg(feature = "test-hooks")]
pub(super) fn stale() -> bool {
    STALE.with(Cell::get)
}

#[cfg(not(feature = "test-hooks"))]
pub(super) fn stale() -> bool {
    false
}

pub(super) fn reused(
    order: &InitOrder,
    overflowed: bool,
    program: &Program<'_>,
    scoping: &Scoping,
) {
    #[cfg(feature = "test-hooks")]
    REUSES.fetch_add(1, Ordering::SeqCst);
    if !auditing() {
        return;
    }
    let fresh = try_scan_init_order(program, scoping);
    let same = match &fresh {
        Some(fresh) => !overflowed && order.same_facts(fresh),
        None => overflowed,
    };
    if !same {
        violation();
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn violation() -> ! {
    let message = "order audit: a reused init order differs from a fresh scan of the program";
    if FORCED.load(Ordering::SeqCst) == FROM_ENV && from_env() {
        eprintln!("{message}");
        std::process::abort();
    }
    panic!("{message}");
}

#[cfg(target_arch = "wasm32")]
fn violation() {}
