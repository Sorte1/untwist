use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;

#[cfg(not(target_arch = "wasm32"))]
const AUDIT_VAR: &str = "UNTWIST_PROBE_AUDIT";

const FROM_ENV: u8 = 0;
const FORCED_ON: u8 = 1;
const FORCED_OFF: u8 = 2;

static FORCED: AtomicU8 = AtomicU8::new(FROM_ENV);
static CHECKS: AtomicU64 = AtomicU64::new(0);

#[cfg(not(target_arch = "wasm32"))]
fn from_env() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var(AUDIT_VAR).is_ok_and(|value| !value.is_empty() && value != "0")
    })
}

#[cfg(target_arch = "wasm32")]
fn from_env() -> bool {
    false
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
pub fn audit_probes_for_tests(on: bool) {
    let forced = if on { FORCED_ON } else { FORCED_OFF };
    FORCED.store(forced, Ordering::SeqCst);
}

#[doc(hidden)]
pub fn probe_checks_for_tests() -> u64 {
    CHECKS.load(Ordering::SeqCst)
}

pub(crate) fn check(filtered: bool, probed: bool) {
    CHECKS.fetch_add(1, Ordering::Relaxed);
    if filtered == probed {
        return;
    }
    let message = format!(
        "probe audit: the call filter gave {filtered} where the bundle probes give {probed}"
    );
    if FORCED.load(Ordering::SeqCst) == FROM_ENV && from_env() {
        eprintln!("{message}");
        std::process::abort();
    }
    panic!("{message}");
}
