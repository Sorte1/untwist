mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

use rustc_hash::FxHashSet;
use untwist_eval::budget::Budget;
use untwist_eval::decode::{
    audit_held_units_for_tests, held_replays_for_tests, Call, Decoded, DecoderProgram,
    InterpEvaluator,
};
use untwist_eval::heap::HeapLedger;
use untwist_eval::mutants::replay_held_units_unshifted_for_tests;
use untwist_eval::rotation::RotationMemo;
use untwist_eval::test_hooks::keep_units_from_steps;

static SERIAL: Mutex<()> = Mutex::new(());

const ROTATED: &str = "\
function a() { var h = ['3', '1', '2']; a = function () { return h; }; return a(); }
function b(c, d) {
  var e = a();
  return (b = function (f, g) { f = f - 0x0; var i = e[f]; return i; }), b(c, d);
}
(function (c, d) {
  var k = b, f = c();
  while (!![]) {
    try {
      var g = parseInt(k(0x0)) * 0x1 + parseInt(k(0x1)) * 0x2 + parseInt(k(0x2)) * 0x3;
      if (g === d) break;
      else f['push'](f['shift']());
    } catch (h) { f['push'](f['shift']()); }
  }
})(a, 0xe);
b(0x0);
b(0x1);
b(0x2);";

const LIMIT: u64 = 1 << 30;

#[derive(Debug, PartialEq)]
struct Run {
    values: Vec<Option<String>>,
    steps: u64,
    peak_call_depth: u32,
    searches: usize,
    hits: usize,
    stored: usize,
    live: u64,
    peak: u64,
}

fn rendered(values: Vec<Option<Decoded>>) -> Vec<Option<String>> {
    values
        .iter()
        .map(|value| value.as_ref().map(common::render_decoded))
        .collect()
}

fn decode_once(
    (program, calls): (&DecoderProgram<'_>, &[Call<'_>]),
    memo: &mut RotationMemo,
    ledger: &std::rc::Rc<HeapLedger>,
) -> Run {
    let mut evaluator = InterpEvaluator::new(Budget::new(1 << 24));
    evaluator.heap = Some(ledger.clone());
    let values = evaluator
        .decode_partial_with_memo(program, calls, memo, &FxHashSet::default())
        .expect("decode must not bail");
    Run {
        values: rendered(values),
        steps: evaluator.budget.steps_used(),
        peak_call_depth: evaluator.budget.peak_call_depth(),
        searches: memo.searches(),
        hits: memo.hits(),
        stored: memo.stored(),
        live: ledger.live(),
        peak: ledger.peak(),
    }
}

fn twice(keep_held: bool) -> (Run, Run, u64) {
    common::with_program(ROTATED, |program| {
        let decoder_program = common::decoder_program(program, "a", &["b"], Some(0));
        let calls = common::calls_for(program, 0);
        let unit = (&decoder_program, calls.as_slice());
        let ledger = HeapLedger::new(LIMIT);
        let mut memo = RotationMemo::default();
        memo.hold_units(true);
        let first = decode_once(unit, &mut memo, &ledger);
        if keep_held {
            memo.keep_held_units();
        } else {
            memo.drop_held_units();
        }
        let replays = held_replays_for_tests();
        let second = decode_once(unit, &mut memo, &ledger);
        (first, second, held_replays_for_tests() - replays)
    })
}

fn guarded<R>(audit: bool, body: impl FnOnce() -> R) -> R {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    keep_units_from_steps(Some(0));
    audit_held_units_for_tests(audit);
    let result = catch_unwind(AssertUnwindSafe(body));
    replay_held_units_unshifted_for_tests(false);
    audit_held_units_for_tests(false);
    keep_units_from_steps(None);
    result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

#[test]
fn a_held_unit_replays_what_the_memo_hit_decode_would_give() {
    let (held_first, held_second, replays) = guarded(true, || twice(true));
    let (first, second, fresh_replays) = guarded(false, || twice(false));
    assert_eq!(replays, 1);
    assert_eq!(fresh_replays, 0);
    assert_eq!(held_first, first);
    assert_eq!(held_second, second);
    assert_eq!(second.values, first.values);
    assert_eq!((second.searches, second.hits, second.stored), (1, 1, 1));
}

#[test]
fn a_dropped_held_unit_is_decoded_again() {
    let (_, _, replays) = guarded(false, || twice(false));
    assert_eq!(replays, 0);
}

#[test]
fn the_audit_catches_a_held_unit_that_replays_the_search_counts() {
    let caught = guarded(true, || {
        replay_held_units_unshifted_for_tests(true);
        catch_unwind(AssertUnwindSafe(|| twice(true))).is_err()
    });
    assert!(caught);
}

#[test]
fn without_the_audit_the_unshifted_replay_goes_unnoticed_but_differs() {
    let (_, second, replays) = guarded(false, || {
        replay_held_units_unshifted_for_tests(true);
        twice(true)
    });
    let (_, reference, _) = guarded(false, || twice(false));
    assert_eq!(replays, 1);
    assert_ne!(
        (second.searches, second.hits),
        (reference.searches, reference.hits)
    );
}

#[test]
fn a_unit_decoded_while_not_holding_is_never_kept_for_a_retry() {
    let replays = guarded(false, || {
        common::with_program(ROTATED, |program| {
            let decoder_program = common::decoder_program(program, "a", &["b"], Some(0));
            let calls = common::calls_for(program, 0);
            let unit = (&decoder_program, calls.as_slice());
            let ledger = HeapLedger::new(LIMIT);
            let mut memo = RotationMemo::default();
            decode_once(unit, &mut memo, &ledger);
            memo.keep_held_units();
            let replays = held_replays_for_tests();
            decode_once(unit, &mut memo, &ledger);
            held_replays_for_tests() - replays
        })
    });
    assert_eq!(replays, 0);
}

#[test]
fn a_held_unit_is_kept_on_its_first_sighting_below_the_step_floor() {
    let (first, _, _) = guarded(false, || twice(false));
    let replays = guarded(true, || {
        keep_units_from_steps(Some(first.steps + 1));
        twice(true).2
    });
    assert_eq!(replays, 1);
}

fn after_a_partial_decode(floor: Option<u64>, hold: bool) -> (Run, Run, u64) {
    common::with_program(ROTATED, |program| {
        let decoder_program = common::decoder_program(program, "a", &["b"], Some(0));
        let calls = common::calls_for(program, 0);
        let unit = (&decoder_program, calls.as_slice());
        let ledger = HeapLedger::new(LIMIT);
        let mut memo = RotationMemo::default();
        decode_once((&decoder_program, &calls[..1]), &mut memo, &ledger);
        keep_units_from_steps(floor);
        memo.hold_units(hold);
        let first = decode_once(unit, &mut memo, &ledger);
        memo.keep_held_units();
        keep_units_from_steps(Some(0));
        let replays = held_replays_for_tests();
        let second = decode_once(unit, &mut memo, &ledger);
        (first, second, held_replays_for_tests() - replays)
    })
}

#[test]
fn a_first_sighting_below_the_step_floor_is_held_while_a_retry_may_follow() {
    let (unheld, _, _) = guarded(false, || after_a_partial_decode(Some(0), false));
    let floor = Some(unheld.steps + 1);
    let (_, _, skipped) = guarded(false, || after_a_partial_decode(floor, false));
    let (first, second, replays) = guarded(true, || after_a_partial_decode(floor, true));
    assert_eq!(skipped, 0);
    assert_eq!(replays, 1);
    assert_eq!(second.values, first.values);
    assert_eq!((second.searches, second.stored), (first.searches, 1));
}
