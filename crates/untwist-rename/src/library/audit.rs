#[cfg(feature = "test-hooks")]
use std::sync::atomic::AtomicU64;
use std::sync::atomic::{AtomicU8, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;

use super::LibraryNames;

const FROM_ENV: u8 = 0;
const FORCED_ON: u8 = 1;
const FORCED_OFF: u8 = 2;

struct Switch {
    #[cfg(not(target_arch = "wasm32"))]
    var: &'static str,
    #[cfg(not(target_arch = "wasm32"))]
    env: OnceLock<bool>,
    forced: AtomicU8,
}

impl Switch {
    #[cfg(not(target_arch = "wasm32"))]
    const fn new(var: &'static str) -> Self {
        Self {
            var,
            env: OnceLock::new(),
            forced: AtomicU8::new(FROM_ENV),
        }
    }

    #[cfg(target_arch = "wasm32")]
    const fn new(_var: &'static str) -> Self {
        Self {
            forced: AtomicU8::new(FROM_ENV),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn set_in_env(&self) -> bool {
        *self.env.get_or_init(|| {
            std::env::var(self.var).is_ok_and(|value| !value.is_empty() && value != "0")
        })
    }

    #[cfg(target_arch = "wasm32")]
    fn on(&self) -> bool {
        false
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn on(&self) -> bool {
        match self.forced.load(Ordering::Relaxed) {
            FORCED_ON => true,
            FORCED_OFF => false,
            _ => self.set_in_env(),
        }
    }

    fn force(&self, on: bool) {
        let forced = if on { FORCED_ON } else { FORCED_OFF };
        self.forced.store(forced, Ordering::SeqCst);
    }

    fn violation(&self, message: &str) -> ! {
        #[cfg(not(target_arch = "wasm32"))]
        if self.forced.load(Ordering::SeqCst) == FROM_ENV && self.set_in_env() {
            eprintln!("{message}");
            std::process::abort();
        }
        panic!("{message}");
    }
}

static NAMES: Switch = Switch::new("UNTWIST_NAMES_AUDIT");
static SHAPES: Switch = Switch::new("UNTWIST_SHAPES_AUDIT");
static TABLES: Switch = Switch::new("UNTWIST_TABLES_AUDIT");
static KEYS: Switch = Switch::new("UNTWIST_LIBRARY_KEYS_AUDIT");

#[cfg(feature = "test-hooks")]
static QUIET_HITS: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "test-hooks")]
static SHAPE_CHECKS: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "test-hooks")]
static TABLE_CHECKS: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "test-hooks")]
static KEY_CHECKS: AtomicU64 = AtomicU64::new(0);

pub fn auditing() -> bool {
    NAMES.on()
}

pub fn auditing_shapes() -> bool {
    SHAPES.on()
}

pub fn auditing_tables() -> bool {
    TABLES.on()
}

#[doc(hidden)]
pub fn audit_tables_for_tests(on: bool) {
    TABLES.force(on);
}

pub fn auditing_keys() -> bool {
    KEYS.on()
}

#[doc(hidden)]
pub fn audit_keys_for_tests(on: bool) {
    KEYS.force(on);
}

#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn table_checks_for_tests() -> u64 {
    TABLE_CHECKS.load(Ordering::SeqCst)
}

fn table_checked() {
    #[cfg(feature = "test-hooks")]
    TABLE_CHECKS.fetch_add(1, Ordering::SeqCst);
}

pub(super) fn check_parsed_rows(same: bool) {
    table_checked();
    if !same {
        TABLES.violation("tables audit: the canonical row reader differs from the field split");
    }
}

pub(super) fn check_exact_ranges(rows: &[super::table::Row]) {
    table_checked();
    let mut first: rustc_hash::FxHashMap<u64, (usize, usize)> = rustc_hash::FxHashMap::default();
    for (index, row) in rows.iter().enumerate() {
        first
            .entry(row.exact)
            .and_modify(|(_, count)| *count += 1)
            .or_insert((index, 1));
    }
    let differs = first.iter().any(|(&exact, &(start, count))| {
        super::table::exact_range(rows, exact) != (start..start + count)
    });
    if differs {
        TABLES.violation("tables audit: a binary-searched exact range differs from the hashed one");
    }
}

pub(super) fn check_inflated(same: bool) {
    table_checked();
    if !same {
        TABLES.violation("tables audit: a table inflated into a stated-size buffer differs from the growing inflate");
    }
}

pub(super) fn check_merged_table(same: bool) {
    table_checked();
    if !same {
        TABLES.violation("tables audit: a table merged from parsed parts differs from one merged from whole tables");
    }
}

#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn key_checks_for_tests() -> u64 {
    KEY_CHECKS.load(Ordering::SeqCst)
}

pub fn check_printed_keys(same: bool) {
    #[cfg(feature = "test-hooks")]
    KEY_CHECKS.fetch_add(1, Ordering::SeqCst);
    if !same {
        KEYS.violation(
            "library keys audit: the keys of the printed program differ from the keys of its printed text",
        );
    }
}

#[doc(hidden)]
pub fn audit_names_for_tests(on: bool) {
    NAMES.force(on);
}

#[doc(hidden)]
pub fn audit_shapes_for_tests(on: bool) {
    SHAPES.force(on);
}

#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn quiet_hits_for_tests() -> u64 {
    QUIET_HITS.load(Ordering::SeqCst)
}

#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn shape_checks_for_tests() -> u64 {
    SHAPE_CHECKS.load(Ordering::SeqCst)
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
        NAMES.violation(
            "names audit: a quiet library match was reused for a program whose shape key moved",
        );
    }
    if !same_names {
        NAMES.violation("names audit: a quiet library match differs from a fresh match");
    }
}

pub(super) fn check_expanded_loose(walked: (u32, u64), fresh: (u32, u64)) {
    #[cfg(feature = "test-hooks")]
    SHAPE_CHECKS.fetch_add(1, Ordering::SeqCst);
    if walked != fresh {
        SHAPES.violation(&format!(
            "shapes audit: an expanded loose key from the program walk {walked:?} differs from the unit's own {fresh:?}"
        ));
    }
}
