#[cfg(feature = "test-hooks")]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicU8, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;

use oxc_ast::ast::Program;

#[cfg(not(target_arch = "wasm32"))]
const AUDIT_VAR: &str = "UNTWIST_MEMO_AUDIT";

const FROM_ENV: u8 = 0;
const FORCED_ON: u8 = 1;
const FORCED_OFF: u8 = 2;

static FORCED: AtomicU8 = AtomicU8::new(FROM_ENV);

#[cfg(feature = "test-hooks")]
static STALE: AtomicBool = AtomicBool::new(false);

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
pub fn audit_memos_for_tests(on: bool) {
    let forced = if on { FORCED_ON } else { FORCED_OFF };
    FORCED.store(forced, Ordering::SeqCst);
}

#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn stale_memo_keys_for_tests(on: bool) {
    STALE.store(on, Ordering::SeqCst);
}

pub(super) fn generations(edits: u64, reported: u64) -> (u64, u64) {
    #[cfg(feature = "test-hooks")]
    if STALE.load(Ordering::SeqCst) {
        return (0, 0);
    }
    (edits, reported)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn printed(program: &Program<'_>) -> Option<u64> {
    auditing().then(|| crate::pass::skip::fingerprint(program))
}

#[cfg(target_arch = "wasm32")]
pub(super) fn printed(_program: &Program<'_>) -> Option<u64> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn unchanged(kind: &'static str, printed: Option<u64>, program: &Program<'_>) {
    let Some(printed) = printed.filter(|_| auditing()) else {
        return;
    };
    if printed != crate::pass::skip::fingerprint(program) {
        violation(format!(
            "memo audit: {kind} was recalled for a program that changed without moving the edit generation or the reported change count"
        ));
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn unchanged(_kind: &'static str, _printed: Option<u64>, _program: &Program<'_>) {}

pub(super) fn violation(message: String) -> ! {
    if FORCED.load(Ordering::SeqCst) == FROM_ENV && from_env() {
        eprintln!("{message}");
        std::process::abort();
    }
    panic!("{message}");
}
