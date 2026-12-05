use untwist_core::pass::PassOptions;
use untwist_testing::node::assert_node_agrees;
use untwist_unminify::{string_literal_in_template, template_literals};

fn lane(source: &str, unsafe_transforms: bool) -> String {
    let alloc = untwist_testing::Allocator::default();
    let opts = PassOptions {
        unsafe_transforms,
        ..PassOptions::default()
    };
    untwist_testing::transform_with(
        &alloc,
        source,
        &[string_literal_in_template::boxed, template_literals::boxed],
        opts,
    )
}

fn default_lane(source: &str) -> String {
    lane(source, false)
}

fn unsafe_lane(source: &str) -> String {
    lane(source, true)
}

fn comparison_lane(source: &str) -> String {
    let alloc = untwist_testing::Allocator::default();
    let opts = PassOptions {
        extended: false,
        ..PassOptions::default()
    };
    untwist_testing::transform_with(
        &alloc,
        source,
        &[string_literal_in_template::boxed, template_literals::boxed],
        opts,
    )
}

const OBFUSCATOR_TEMPLATES: &str = r#"const a = 1, b = { x: 2 };
function f() { return "F"; }
function g() { return "G"; }
console["log"]("Hello\x20"["concat"](a, "\x20and\x20")["concat"](b["x"], "!"), "x".concat(a), "".concat(a).concat(b.x), "a"["concat"](f(), "b")["concat"](g(), "c"));"#;

#[test]
fn the_default_lane_turns_an_obfuscator_concat_chain_into_a_template() {
    let output = default_lane(OBFUSCATOR_TEMPLATES);
    assert!(output.contains("`Hello ${a} and ${b[\"x\"]}!`"), "{output}");
    assert!(output.contains("`x${a}`"), "{output}");
    assert!(output.contains("`${a}${b.x}`"), "{output}");
    assert!(output.contains("`a${f()}b${g()}c`"), "{output}");
    assert!(!output.contains("concat"), "{output}");
    assert_node_agrees(OBFUSCATOR_TEMPLATES, &output);
}

#[test]
fn both_lanes_print_the_same_templates() {
    assert_eq!(
        default_lane(OBFUSCATOR_TEMPLATES),
        unsafe_lane(OBFUSCATOR_TEMPLATES)
    );
}

#[test]
fn the_comparison_mode_keeps_the_calls() {
    let output = comparison_lane(OBFUSCATOR_TEMPLATES);
    assert!(output.contains("concat"), "{output}");
}

const PATCHED_CONCAT: [&str; 6] = [
    r#"String.prototype.concat = function () { return "patched"; }; var a = 1; console.log("x".concat(a, "y"));"#,
    r#"Object.defineProperty(String.prototype, "concat", { value: function () { return "patched"; } }); var a = 1; console.log("x".concat(a, "y"));"#,
    r#"var p = String.prototype; p.concat = function () { return "patched"; }; var a = 1; console.log("x".concat(a, "y"));"#,
    r#"var k = "con" + "cat"; String.prototype[k] = function () { return "patched"; }; var a = 1; console.log("x".concat(a, "y"));"#,
    r#""".__proto__.concat = function () { return "patched"; }; var a = 1; console.log("x".concat(a, "y"));"#,
    r#"globalThis.String.prototype.concat = function () { return "patched"; }; var a = 1; console.log("x".concat(a, "y"));"#,
];

#[test]
fn a_patched_string_concat_keeps_the_calls_in_the_default_lane() {
    for source in PATCHED_CONCAT {
        let output = default_lane(source);
        assert!(output.contains("concat(a, \"y\")"), "{source}\n{output}");
        assert_node_agrees(source, &output);
    }
}

#[test]
fn a_patched_string_concat_is_assumed_away_under_unsafe() {
    let output = unsafe_lane(PATCHED_CONCAT[0]);
    assert!(output.contains("`x${a}y`"), "{output}");
}

const LATER_ARGUMENT_AFTER_A_COERCION: &str = r#"var log = [];
var o = { toString: function () { log.push("toString"); return "o"; } };
function f() { log.push("f"); return "f"; }
var s = "".concat(o, f());
console.log(s, log.join(","));"#;

#[test]
fn a_call_whose_coercion_would_move_past_a_later_argument_is_kept() {
    let output = default_lane(LATER_ARGUMENT_AFTER_A_COERCION);
    assert!(output.contains("\"\".concat(o, f())"), "{output}");
    assert_node_agrees(LATER_ARGUMENT_AFTER_A_COERCION, &output);
}

const LATER_READ_AFTER_A_COERCION: &str = r#"var n = 1;
var o = { toString: function () { n = 2; return "o"; } };
console.log("".concat(o, n));"#;

#[test]
fn a_later_read_that_a_coercion_could_change_is_kept() {
    let output = default_lane(LATER_READ_AFTER_A_COERCION);
    assert!(output.contains("\"\".concat(o, n)"), "{output}");
    assert_node_agrees(LATER_READ_AFTER_A_COERCION, &output);
}

const PRIMITIVE_BEFORE_A_CALL: &str = r#"var log = [];
function f() { log.push("f"); return "f"; }
var a = 1;
console.log("".concat(a + 1, typeof a, -a, f(), "!"), log.join(","));"#;

#[test]
fn arguments_whose_coercion_runs_no_code_may_precede_a_call() {
    let output = default_lane(PRIMITIVE_BEFORE_A_CALL);
    assert!(
        output.contains("`${a + 1}${typeof a}${-a}${f()}!`"),
        "{output}"
    );
    assert_node_agrees(PRIMITIVE_BEFORE_A_CALL, &output);
}

const SPREAD: &str = r#"var xs = [1, 2]; console.log("".concat(...xs));"#;

#[test]
fn a_spread_argument_is_kept() {
    let output = default_lane(SPREAD);
    assert!(output.contains("concat(...xs)"), "{output}");
}

const NOT_A_LITERAL_RECEIVER: &str = r#"var s = "a"; var t = { concat: function () { return "own"; } }; console.log(s.concat(1), t.concat(2));"#;

#[test]
fn only_a_literal_receiver_is_converted() {
    let output = default_lane(NOT_A_LITERAL_RECEIVER);
    assert!(output.contains("s.concat(1)"), "{output}");
    assert!(output.contains("t.concat(2)"), "{output}");
}

const PLUS_STAYS: &str = r#"var o = { valueOf: function () { return 1; }, toString: function () { return "s"; } };
console.log(`a${o}` + o);"#;

#[test]
fn a_plus_concatenation_stays_in_the_default_lane() {
    let output = default_lane(PLUS_STAYS);
    assert!(output.contains("`a${o}` + o"), "{output}");
    assert_node_agrees(PLUS_STAYS, &output);
}
