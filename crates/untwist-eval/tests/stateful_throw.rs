mod common;

use rustc_hash::FxHashSet;
use untwist_eval::bail::EvalResult;
use untwist_eval::decode::{Decoded, InterpEvaluator};
use untwist_eval::rotation::RotationMemo;

fn decoded(source: &str) -> EvalResult<Vec<Option<String>>> {
    common::with_program(source, |program| {
        let decoder_program = common::decoder_program(program, "a", &["b"], None);
        let calls = common::calls_for(program, 0);
        let mut evaluator = InterpEvaluator::default();
        let values = evaluator.decode_partial_with_memo(
            &decoder_program,
            &calls,
            &mut RotationMemo::default(),
            &FxHashSet::default(),
        )?;
        Ok(values
            .iter()
            .map(|value| match value {
                Some(Decoded::Str(text)) => Some(text.to_lossy_string()),
                Some(_) => Some("<other>".to_string()),
                None => None,
            })
            .collect())
    })
}

const THROWS_BEFORE_ITS_MEMO_WRITE: &str = "\
function a() { var h = ['p0', 'p1', 'p2']; a = function () { return h; }; return a(); }
function b(f, g) {
  var e = a();
  return (b = function (f, g) {
    if (b.g === undefined) { b.c = {}; b.g = true; }
    if (b.c[f] === undefined) { b.c[f] = e[f].slice(0); }
    return b.c[f];
  }), b(f, g);
}
b(0);
b(5);
b(1);";

#[test]
fn a_memo_decoder_call_that_throws_from_any_state_is_left_and_the_others_decode() {
    assert_eq!(
        decoded(THROWS_BEFORE_ITS_MEMO_WRITE).expect("decode"),
        vec![Some("p0".to_string()), None, Some("p1".to_string())]
    );
}

const THROWS_ONLY_ON_A_HIT: &str = "\
function a() { var h = ['alpha', 'beta', 'gamma']; a = function () { return h; }; return a(); }
function b(c, d) {
  c = c - 0x0;
  var e = a();
  var f = e[c];
  if (b['init'] === undefined) {
    b['memo'] = {}, b['init'] = !![];
  }
  var i = b['memo'][c];
  if (i !== undefined) throw 'T';
  return i === undefined ? b['memo'][c] = f : f = i, f;
}
b(0x0);
b(0x0);
b(0x1);";

#[test]
fn a_memo_decoder_call_that_throws_only_on_a_hit_refuses_the_unit() {
    let values = decoded(THROWS_ONLY_ON_A_HIT);
    assert!(values.is_err(), "{values:?}");
}

const WRITES_ITS_MEMO_THEN_THROWS: &str = "\
function a() { var h = ['alpha', 'beta', 'gamma']; a = function () { return h; }; return a(); }
function b(c, d) {
  c = c - 0x0;
  var e = a();
  var f = e[c];
  if (b['init'] === undefined) {
    b['memo'] = {}, b['init'] = !![];
  }
  var k = c % 2;
  var i = b['memo'][k];
  return i === undefined ? (b['memo'][k] = f, c === 0 ? (function () { throw 'T'; })() : 0) : f = i, f;
}
b(0x0);
b(0x2);
b(0x1);";

#[test]
fn a_memo_decoder_call_that_writes_state_before_it_throws_refuses_the_unit() {
    let values = decoded(WRITES_ITS_MEMO_THEN_THROWS);
    assert!(values.is_err(), "{values:?}");
}
