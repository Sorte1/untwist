use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;

use oxc_ast::ast::Program;
use rustc_hash::FxHasher;

use crate::print::{print, PrintStyle};

#[cfg(not(target_arch = "wasm32"))]
const AUDIT_VAR: &str = "UNTWIST_SKIP_AUDIT";

static FORCED: AtomicBool = AtomicBool::new(false);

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

pub fn auditing() -> bool {
    FORCED.load(Ordering::Relaxed) || from_env()
}

pub fn violation(message: String) -> ! {
    if from_env() {
        eprintln!("{message}");
        std::process::abort();
    }
    panic!("{message}");
}

#[doc(hidden)]
pub fn audit_skips_for_tests(on: bool) {
    FORCED.store(on, Ordering::SeqCst);
}

pub(super) fn fingerprint(program: &Program<'_>) -> u64 {
    let mut hasher = FxHasher::default();
    print(program, PrintStyle::Compact).hash(&mut hasher);
    hasher.finish()
}
