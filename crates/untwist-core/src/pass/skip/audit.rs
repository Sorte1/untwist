#[cfg(not(target_arch = "wasm32"))]
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;

#[cfg(not(target_arch = "wasm32"))]
use oxc_ast::ast::Program;
#[cfg(not(target_arch = "wasm32"))]
use rustc_hash::FxHasher;

#[cfg(not(target_arch = "wasm32"))]
use crate::print::{print, PrintStyle};

#[cfg(not(target_arch = "wasm32"))]
const AUDIT_VAR: &str = "UNTWIST_SKIP_AUDIT";

const FROM_ENV: u8 = 0;
const FORCED_ON: u8 = 1;
const FORCED_OFF: u8 = 2;

static FORCED: AtomicU8 = AtomicU8::new(FROM_ENV);

static OFF: AtomicBool = AtomicBool::new(false);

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

pub fn violation(message: String) -> ! {
    if FORCED.load(Ordering::SeqCst) == FROM_ENV && from_env() {
        eprintln!("{message}");
        std::process::abort();
    }
    panic!("{message}");
}

pub fn skipping() -> bool {
    !OFF.load(Ordering::Relaxed)
}

#[doc(hidden)]
pub fn skips_off_for_tests(off: bool) {
    OFF.store(off, Ordering::SeqCst);
}

#[doc(hidden)]
pub fn audit_skips_for_tests(on: bool) {
    let forced = if on { FORCED_ON } else { FORCED_OFF };
    FORCED.store(forced, Ordering::SeqCst);
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn fingerprint(program: &Program<'_>) -> u64 {
    let mut hasher = FxHasher::default();
    print(program, PrintStyle::Compact).hash(&mut hasher);
    hasher.finish()
}
