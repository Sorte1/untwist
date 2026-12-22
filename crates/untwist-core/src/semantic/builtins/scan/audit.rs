#[cfg(feature = "test-hooks")]
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU8, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;

use super::super::Builtins;

#[cfg(not(target_arch = "wasm32"))]
const AUDIT_VAR: &str = "UNTWIST_SCAN_AUDIT";

const FROM_ENV: u8 = 0;
const FORCED_ON: u8 = 1;
const FORCED_OFF: u8 = 2;

static FORCED: AtomicU8 = AtomicU8::new(FROM_ENV);

#[cfg(feature = "test-hooks")]
thread_local! {
    static WRONG_SHAPES: Cell<bool> = const { Cell::new(false) };
    static BUILT: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Outcome {
    pub(super) verdict: Builtins,
    pub(super) promise_written: bool,
    pub(super) window_writes: bool,
    pub(super) window_escaped: bool,
}

#[cfg(not(target_arch = "wasm32"))]
fn from_env() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var(AUDIT_VAR).is_ok_and(|value| !value.is_empty() && value != "0")
    })
}

#[cfg(target_arch = "wasm32")]
pub(super) fn auditing() -> bool {
    false
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn auditing() -> bool {
    match FORCED.load(Ordering::Relaxed) {
        FORCED_ON => true,
        FORCED_OFF => false,
        _ => from_env(),
    }
}

#[doc(hidden)]
pub fn audit_scans_for_tests(on: bool) {
    let forced = if on { FORCED_ON } else { FORCED_OFF };
    FORCED.store(forced, Ordering::SeqCst);
}

pub(super) fn same(lazy: &Outcome, full: &Outcome) {
    assert!(
        lazy == full,
        "scan audit: the lazy scan gave {lazy:?}, the full-fact scan {full:?}"
    );
}

#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn wrong_numeric_shapes_for_tests(on: bool) {
    WRONG_SHAPES.with(|wrong| wrong.set(on));
}

#[cfg(feature = "test-hooks")]
pub(super) fn wrong_shapes() -> bool {
    WRONG_SHAPES.with(Cell::get)
}

#[cfg(not(feature = "test-hooks"))]
pub(super) fn wrong_shapes() -> bool {
    false
}

#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn take_built_facts_for_tests() -> Vec<&'static str> {
    BUILT.with(|built| built.take())
}

#[cfg(feature = "test-hooks")]
pub(super) fn built(fact: &'static str) {
    crate::budget::outlasting(|| BUILT.with(|built| built.borrow_mut().push(fact)));
}

#[cfg(not(feature = "test-hooks"))]
pub(super) fn built(_fact: &'static str) {}
