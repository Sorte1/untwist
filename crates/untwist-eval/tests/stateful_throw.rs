mod common;

use rustc_hash::FxHashSet;
use untwist_eval::bail::EvalResult;
use untwist_eval::decode::{Decoded, InterpEvaluator};
use untwist_eval::rotation::RotationMemo;

fn decoded(source: &str) -> EvalResult<Vec<Option<String>>> {
    decoded_excusing(source, &[]).map(|(values, _)| values)
}

type Excused = (Vec<Option<String>>, Vec<usize>);

fn decoded_excusing(source: &str, excusable: &[usize]) -> EvalResult<Excused> {
    common::with_program(source, |program| {
        let decoder_program = common::decoder_program(program, "a", &["b"], None);
        let calls = common::calls_for(program, 0);
        let mut evaluator = InterpEvaluator {
            excusable_calls: excusable.iter().copied().collect(),
            ..InterpEvaluator::default()
        };
        let values = evaluator.decode_partial_with_memo(
            &decoder_program,
            &calls,
            &mut RotationMemo::default(),
            &FxHashSet::default(),
        )?;
        let mut excused: Vec<usize> = evaluator.excused_calls.iter().copied().collect();
        excused.sort_unstable();
        let texts = values
            .iter()
            .map(|value| match value {
                Some(Decoded::Str(text)) => Some(text.to_lossy_string()),
                Some(_) => Some("<other>".to_string()),
                None => None,
            })
            .collect();
        Ok((texts, excused))
    })
}

const THROWS_BEFORE_ANY_STATE_ACCESS: &str = "\
function a() { var h = ['p0', 'p1', 'p2']; a = function () { return h; }; return a(); }
function b(f, g) {
  var e = a();
  return (b = function (f, g) {
    var s = e[f].slice(0);
    if (b.g === undefined) { b.c = {}; b.g = true; }
    if (b.c[f] === undefined) { b.c[f] = s; }
    return b.c[f];
  }), b(f, g);
}
b(0);
b(5);
b(1);";

#[test]
fn a_memo_decoder_call_that_throws_before_any_state_access_is_left_and_the_others_decode() {
    assert_eq!(
        decoded(THROWS_BEFORE_ANY_STATE_ACCESS).expect("decode"),
        vec![Some("p0".to_string()), None, Some("p1".to_string())]
    );
}

const THROWS_AFTER_A_MEMO_MISS: &str = "\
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
fn a_memo_decoder_call_that_reads_decoder_state_before_it_throws_refuses_the_unit() {
    let values = decoded(THROWS_AFTER_A_MEMO_MISS);
    assert!(values.is_err(), "{values:?}");
}

const MEMO_DECODER: &str = "\
function a() { var h = ['alpha', 'beta', 'gamma', 'delta']; a = function () { return h; }; return a(); }
function b(c, d) {
  c = c - 0x0;
  var e = a();
  var f = e[c];
  if (b['init'] === undefined) {
    b['memo'] = {}, b['init'] = !![];
  }
  var i = b['memo'][c];
";

const MEMO_DECODER_TAIL: &str = "\
  return i === undefined ? b['memo'][c] = f : f = i, f;
}
";

fn memo_unit(miss_line: &str, calls: &str) -> String {
    format!("{MEMO_DECODER}{miss_line}\n{MEMO_DECODER_TAIL}{calls}")
}

#[test]
fn a_thrown_call_that_returns_on_a_hit_a_later_call_fills_refuses_the_unit() {
    let source = memo_unit(
        "  if (i === undefined) f = f + d.length;",
        "b(0x1, 'good');\nb(0x0);\nb(0x0, 'good');\n",
    );
    let values = decoded(&source);
    assert!(values.is_err(), "{values:?}");
}

#[test]
fn a_thrown_call_that_writes_the_memo_only_on_a_hit_refuses_the_unit() {
    let source = memo_unit(
        "  if (d === 'bad') { if (i !== undefined) b['memo'][c] = f + '!'; throw 'T'; }",
        "b(0x1, 'good');\nb(0x0, 'bad');\nb(0x0, 'good');\n",
    );
    let values = decoded(&source);
    assert!(values.is_err(), "{values:?}");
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

fn texts(values: &[Option<&str>]) -> Vec<Option<String>> {
    values
        .iter()
        .map(|value| value.map(str::to_string))
        .collect()
}

#[test]
fn an_excused_call_leaves_none_of_the_state_it_wrote_before_it_threw() {
    let (values, excused) = decoded_excusing(WRITES_ITS_MEMO_THEN_THROWS, &[0]).expect("decode");
    assert_eq!(values, texts(&[None, Some("gamma"), Some("beta")]));
    assert_eq!(excused, [0]);
}

#[test]
fn an_excused_call_between_two_others_changes_neither() {
    let source = WRITES_ITS_MEMO_THEN_THROWS.replace(
        "b(0x0);\nb(0x2);\nb(0x1);",
        "b(0x1);\nb(0x0);\nb(0x2);\nb(0x1);",
    );
    let (values, excused) = decoded_excusing(&source, &[1]).expect("decode");
    assert_eq!(
        values,
        texts(&[Some("beta"), None, Some("gamma"), Some("beta")])
    );
    assert_eq!(excused, [1]);
}

#[test]
fn a_throwing_call_that_is_not_excusable_refuses_the_unit() {
    for excusable in [&[1usize][..], &[1, 2]] {
        let values = decoded_excusing(WRITES_ITS_MEMO_THEN_THROWS, excusable);
        assert!(values.is_err(), "{values:?}");
    }
}

#[test]
fn one_excused_call_does_not_excuse_another() {
    let source = format!("{WRITES_ITS_MEMO_THEN_THROWS}\nb(0x0);");
    let values = decoded_excusing(&source, &[0]);
    assert!(values.is_err(), "{values:?}");
}

#[test]
fn an_excusable_call_that_returns_is_decoded() {
    let (values, excused) = decoded_excusing(THROWS_BEFORE_ANY_STATE_ACCESS, &[0]).expect("decode");
    assert_eq!(values, texts(&[Some("p0"), None, Some("p1")]));
    assert_eq!(excused, [0usize; 0]);
}

#[test]
fn a_call_that_throws_only_once_an_earlier_one_is_skipped_is_excused_in_a_later_pass() {
    let source = WRITES_ITS_MEMO_THEN_THROWS.replace("c === 0 ?", "k === 0 ?");
    let (values, excused) = decoded_excusing(&source, &[0, 1]).expect("decode");
    assert_eq!(values, texts(&[None, None, Some("beta")]));
    assert_eq!(excused, [0, 1]);
}
