use std::sync::atomic::{AtomicU8, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;

use untwist_core::pass::RunReport;

#[cfg(not(target_arch = "wasm32"))]
const AUDIT_VAR: &str = "UNTWIST_JSX_AUDIT";

const FROM_ENV: u8 = 0;
const FORCED_ON: u8 = 1;
const FORCED_OFF: u8 = 2;

static FORCED: AtomicU8 = AtomicU8::new(FROM_ENV);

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
pub(crate) fn auditing() -> bool {
    false
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn auditing() -> bool {
    match FORCED.load(Ordering::Relaxed) {
        FORCED_ON => true,
        FORCED_OFF => false,
        _ => from_env(),
    }
}

#[doc(hidden)]
pub fn audit_jsx_for_tests(on: bool) {
    let forced = if on { FORCED_ON } else { FORCED_OFF };
    FORCED.store(forced, Ordering::SeqCst);
}

pub(crate) fn check(report: &RunReport) {
    if report.total_changes == 0 && report.notes.is_empty() {
        return;
    }
    let message = format!(
        "jsx audit: the pre-scan skipped a jsx stage that made {} changes and {} notes",
        report.total_changes,
        report.notes.len()
    );
    if FORCED.load(Ordering::SeqCst) == FROM_ENV && from_env() {
        eprintln!("{message}");
        std::process::abort();
    }
    panic!("{message}");
}
