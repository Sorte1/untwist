#[cfg(feature = "test-hooks")]
use std::sync::atomic::AtomicU64;
use std::sync::atomic::{AtomicU8, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;

use super::LibraryNames;

#[cfg(not(target_arch = "wasm32"))]
const AUDIT_VAR: &str = "UNTWIST_NAMES_AUDIT";

const FROM_ENV: u8 = 0;
const FORCED_ON: u8 = 1;
const FORCED_OFF: u8 = 2;

static FORCED: AtomicU8 = AtomicU8::new(FROM_ENV);

#[cfg(feature = "test-hooks")]
static QUIET_HITS: AtomicU64 = AtomicU64::new(0);

#[cfg(not(target_arch = "wasm32"))]
fn from_env() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var(AUDIT_VAR).is_ok_and(|value| !value.is_empty() && value != "0")
    })
}

#[cfg(target_arch = "wasm32")]
pub fn auditing() -> bool {
    false
}

#[cfg(not(target_arch = "wasm32"))]
pub fn auditing() -> bool {
    match FORCED.load(Ordering::Relaxed) {
        FORCED_ON => true,
        FORCED_OFF => false,
        _ => from_env(),
    }
}

#[doc(hidden)]
pub fn audit_names_for_tests(on: bool) {
    let forced = if on { FORCED_ON } else { FORCED_OFF };
    FORCED.store(forced, Ordering::SeqCst);
}

#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn quiet_hits_for_tests() -> u64 {
    QUIET_HITS.load(Ordering::SeqCst)
}

pub(super) fn quiet_hit() {
    #[cfg(feature = "test-hooks")]
    QUIET_HITS.fetch_add(1, Ordering::SeqCst);
}

pub(super) fn same_names(left: &LibraryNames, right: &LibraryNames) -> bool {
    left.names == right.names && left.conflicts == right.conflicts && left.hits == right.hits
}

pub(super) fn check(same_key: bool, same_names: bool) {
    if !same_key {
        violation(
            "names audit: a quiet library match was reused for a program whose shape key moved",
        );
    }
    if !same_names {
        violation("names audit: a quiet library match differs from a fresh match");
    }
}

fn violation(message: &str) -> ! {
    #[cfg(not(target_arch = "wasm32"))]
    if FORCED.load(Ordering::SeqCst) == FROM_ENV && from_env() {
        eprintln!("{message}");
        std::process::abort();
    }
    panic!("{message}");
}
