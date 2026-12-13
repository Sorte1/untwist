use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const PRELUDE: &str = "var u, o = {}; function F() {}";

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        unpack: false,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn default_lane(source: &str) -> String {
    lane(source, false)
}

fn unsafe_lane(source: &str) -> String {
    lane(source, true)
}

fn caught(line: &str) -> String {
    format!("(() => {{ {PRELUDE} try {{ {line} }} catch (e) {{ console.log(e.message); }} }})();")
}

fn lines_equal(lines: &[&str]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let rows: Vec<(String, String)> = lines
        .iter()
        .map(|line| (line.to_string(), caught(line)))
        .collect();
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn folds_in_both_lanes(line: &str, kept: &str) {
    let source = caught(line);
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains(kept), "{line}\n{code}");
    }
}

#[test]
fn a_sequence_in_a_destructured_initialiser_keeps_its_text() {
    lines_equal(&["var { q } = (u, F());"]);
}

#[test]
fn a_sequence_in_a_for_of_source_still_splits_as_premise_15_states() {
    let source = caught("for (const x of (u, [1]));");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("for (const x of [1])"), "{code}");
    }
}

#[test]
fn a_string_concat_in_a_printed_callee_keeps_its_text() {
    lines_equal(&["(\"a\" + \"b\").c();"]);
}

#[test]
fn a_void_zero_callee_keeps_its_text() {
    lines_equal(&["(void 0)();"]);
}

#[test]
fn a_void_zero_destructured_initialiser_keeps_its_text() {
    lines_equal(&["var { q } = void 0;"]);
}

#[test]
fn a_constant_method_call_in_a_callee_keeps_its_text() {
    lines_equal(&["\"abc\".slice(1)();"]);
}

#[test]
fn a_literal_sequence_callee_keeps_its_text() {
    lines_equal(&["(1, 2)();"]);
}

#[test]
fn an_object_literal_member_callee_keeps_its_text() {
    lines_equal(&["({ a: 1 }).a();"]);
}

#[test]
fn a_void_zero_for_of_source_keeps_its_text() {
    lines_equal(&["for (const q of void 0);"]);
}

#[test]
fn a_nullish_pair_callee_keeps_its_text() {
    lines_equal(&["(u !== null && u !== void 0 ? u : u)();"]);
}

#[test]
fn a_right_nested_logical_prints_flat_as_premise_15_states() {
    let source = caught("var { q } = u || (u || null);");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("u || u || null"), "{code}");
    }
}

#[test]
fn the_same_rewrites_still_fire_where_no_message_prints_them() {
    folds_in_both_lanes("o.p = void 0; console.log(o.p);", "void 0");
    folds_in_both_lanes("console.log(\"a\" + \"b\");", "\"a\" + \"b\"");
    folds_in_both_lanes("console.log(\"abc\".slice(1));", "slice");
    folds_in_both_lanes("var q = (u, F()); console.log(q);", "(u, F())");
    folds_in_both_lanes(
        "console.log(u !== null && u !== void 0 ? u : 1);",
        "!== null",
    );
    folds_in_both_lanes("var { q } = (u, { q: 1 }); console.log(q);", "(u,");
    folds_in_both_lanes(
        "o.ab = () => 1; console.log(o[\"a\" + \"b\"]());",
        "\"a\" + \"b\"",
    );
}

#[test]
fn a_string_method_call_still_folds_its_receiver_while_the_prototypes_are_unwritten() {
    folds_in_both_lanes("console.log((\"3|0\" + \"|1\").split(\"|\"));", "\"3|0\" +");
    folds_in_both_lanes(
        "console.log((\"20\" + \"26-11\").match(/(\\d+)-(\\d+)/).slice(1));",
        "\"20\" +",
    );
    folds_in_both_lanes(
        "console.log([1 + 2, 3].map(function (x) { return x; }));",
        "1 + 2",
    );
}

#[test]
fn a_written_string_prototype_still_folds_the_receiver_as_premise_16_states() {
    folds_in_both_lanes(
        "String.prototype.padStart = function () { return 1; }; console.log((\"pa\" + \"d\").padStart(4));",
        "\"pa\" + \"d\"",
    );
}
