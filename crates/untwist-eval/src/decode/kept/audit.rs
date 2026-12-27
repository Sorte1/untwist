use std::rc::Rc;
#[cfg(feature = "test-hooks")]
use std::sync::atomic::AtomicU64;
use std::sync::atomic::{AtomicU8, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;

use rustc_hash::FxHashSet;

use super::super::{Decoded, InterpEvaluator};
use super::{Replayed, UnitResult};
use crate::bail::Bail;
use crate::budget::Budget;
use crate::heap::HeapLedger;
use crate::object::ProtoRead;
use crate::rotation::{MemoCounters, RotationMemo};
use crate::value::JsString;

#[cfg(not(target_arch = "wasm32"))]
const AUDIT_VAR: &str = "UNTWIST_DECODE_AUDIT";

const FROM_ENV: u8 = 0;
const FORCED_ON: u8 = 1;
const FORCED_OFF: u8 = 2;

static FORCED: AtomicU8 = AtomicU8::new(FROM_ENV);

#[cfg(feature = "test-hooks")]
static HELD_REPLAYS: AtomicU64 = AtomicU64::new(0);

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
pub fn audit_held_units_for_tests(on: bool) {
    let forced = if on { FORCED_ON } else { FORCED_OFF };
    FORCED.store(forced, Ordering::SeqCst);
}

#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn held_replays_for_tests() -> u64 {
    HELD_REPLAYS.load(Ordering::SeqCst)
}

pub(crate) fn note_replay(replayed: &Replayed) {
    #[cfg(feature = "test-hooks")]
    if replayed.held {
        HELD_REPLAYS.fetch_add(1, Ordering::SeqCst);
    }
    #[cfg(not(feature = "test-hooks"))]
    let _ = replayed;
}

type Totals = (u64, u64, u32, u32, u32);

fn totals(budget: &Budget) -> Totals {
    (
        budget.steps_used(),
        budget.steps_left(),
        budget.call_depth(),
        budget.peak_call_depth(),
        budget.nesting_depth(),
    )
}

type Plain = Result<Vec<Option<Decoded>>, Bail>;

fn plain(result: &UnitResult) -> Plain {
    result.as_ref().map_err(Clone::clone).map(|values| {
        values
            .iter()
            .map(|value| value.as_ref().map(uncharged))
            .collect()
    })
}

fn uncharged(value: &Decoded) -> Decoded {
    match value {
        Decoded::Str(text) => Decoded::Str(JsString::charged(text.units().to_vec(), None)),
        other => other.clone(),
    }
}

#[derive(PartialEq, Debug)]
struct Seen {
    result: Plain,
    budget: Totals,
    notes: Vec<String>,
    proto_reads: Vec<ProtoRead>,
    builtin_roots: Vec<&'static str>,
    thrown: Vec<usize>,
    counted: (usize, usize),
    live: Option<u64>,
    peak: Option<u64>,
}

fn sorted(thrown: &FxHashSet<usize>) -> Vec<usize> {
    let mut thrown: Vec<usize> = thrown.iter().copied().collect();
    thrown.sort_unstable();
    thrown
}

fn ledger_state(ledger: Option<&Rc<HeapLedger>>) -> (Option<u64>, Option<u64>) {
    (
        ledger.map(|ledger| ledger.live()),
        ledger.map(|ledger| ledger.peak()),
    )
}

fn seen(
    evaluator: &InterpEvaluator,
    result: &UnitResult,
    counted: (usize, usize),
    from: &InterpEvaluator,
) -> Seen {
    let (live, peak) = ledger_state(evaluator.heap.as_ref());
    Seen {
        result: plain(result),
        budget: totals(&evaluator.budget),
        notes: evaluator.notes[from.notes.len()..].to_vec(),
        proto_reads: evaluator.proto_reads[from.proto_reads.len()..].to_vec(),
        builtin_roots: evaluator.builtin_roots[from.builtin_roots.len()..].to_vec(),
        thrown: sorted(&evaluator.thrown_calls),
        counted,
        live,
        peak,
    }
}

pub(crate) struct Fresh {
    before: InterpEvaluator,
    seen: Seen,
}

fn twin(evaluator: &InterpEvaluator) -> InterpEvaluator {
    InterpEvaluator {
        budget: evaluator.budget,
        heap: evaluator.heap.clone(),
        notes: evaluator.notes.clone(),
        proto_reads: evaluator.proto_reads.clone(),
        builtin_roots: evaluator.builtin_roots.clone(),
        thrown_calls: evaluator.thrown_calls.clone(),
        excusable_calls: evaluator.excusable_calls.clone(),
        excused_calls: evaluator.excused_calls.clone(),
        mixed_state: evaluator.mixed_state.clone(),
    }
}

fn delta(now: MemoCounters, then: MemoCounters) -> (usize, usize) {
    (
        now.searches.saturating_sub(then.searches),
        now.hits.saturating_sub(then.hits),
    )
}

impl Fresh {
    pub(crate) fn of(
        evaluator: &InterpEvaluator,
        memo: &mut RotationMemo,
        decode: impl FnOnce(&mut InterpEvaluator, &mut RotationMemo) -> UnitResult,
    ) -> Self {
        let before = twin(evaluator);
        let mut fresh = twin(evaluator);
        let counters = memo.counters();
        let (_, peak) = ledger_state(evaluator.heap.as_ref());
        let result = decode(&mut fresh, memo);
        let after = memo.counters();
        let seen = seen(&fresh, &result, delta(after, counters), &before);
        drop(result);
        memo.restore_counted(counters);
        if let (Some(ledger), Some(peak)) = (evaluator.heap.as_ref(), peak) {
            ledger.restore_peak(peak);
        }
        if after.stored != counters.stored {
            violation("decode audit: the recomputed unit stored a rotation".to_string());
        }
        Self { before, seen }
    }

    pub(crate) fn check(&self, evaluator: &InterpEvaluator, replayed: &Replayed) {
        let counted = (replayed.searches, replayed.hits);
        let reused = seen(evaluator, &replayed.result, counted, &self.before);
        if reused != self.seen {
            violation(format!(
                "decode audit: a held unit replayed {reused:?} where a fresh decode gives {:?}",
                self.seen
            ));
        }
    }
}

fn violation(message: String) -> ! {
    if FORCED.load(Ordering::SeqCst) == FROM_ENV && from_env() {
        eprintln!("{message}");
        std::process::abort();
    }
    panic!("{message}");
}
