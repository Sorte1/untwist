mod common;

use common::{conservative_run, run_ctors_extended};
use oxc_allocator::Allocator;
use untwist_core::pass::{Pass, Safety};
use untwist_deobfuscate::immediate_calls::boxed;

fn rewritten(source: &str) -> String {
    let alloc = Allocator::default();
    run_ctors_extended(&alloc, source, &[boxed])
        .trim()
        .to_string()
}

fn left_alone(source: &str) {
    assert_eq!(rewritten(source), source.trim(), "{source}");
}

#[test]
fn a_call_of_a_function_that_returns_a_literal_becomes_the_literal() {
    assert_eq!(
        rewritten("x = function () {\n  return \"a\";\n}();"),
        "x = \"a\";"
    );
    assert_eq!(
        rewritten("x += function () {\n  return 968215 ^ 968214;\n}();"),
        "x += 968215 ^ 968214;"
    );
    assert_eq!(
        rewritten("this.w = function () {\n  return !0;\n}();"),
        "this.w = !0;"
    );
}

#[test]
fn a_returned_value_that_reads_anything_is_left_alone() {
    left_alone("x = function () {\n  return a;\n}();");
    left_alone("x = function () {\n  return \"a\".length;\n}();");
    left_alone("x = function () {\n  return this;\n}();");
    left_alone("x = function () {\n  return f();\n}();");
    left_alone("x = function () {\n  return delete 1;\n}();");
}

#[test]
fn a_literal_function_with_arguments_parameters_or_more_statements_is_left_alone() {
    left_alone("x = function () {\n  return 1;\n}(f());");
    left_alone("x = function (a) {\n  return 1;\n}();");
    left_alone("x = function () {\n  f();\n  return 1;\n}();");
    left_alone("x = function () {\n  \"use strict\";\n  return 1;\n}();");
    left_alone("x = function* () {\n  return 1;\n}();");
    left_alone("x = async function () {\n  return 1;\n}();");
    left_alone("x = function g() {\n  return 1;\n}();");
}

#[test]
fn a_binary_wrapper_called_on_the_spot_becomes_the_operation() {
    assert_eq!(
        rewritten("var p = function (s, h) {\n  return s + h;\n}(a[0] + a[1], a[a.length - 1]);"),
        "var p = a[0] + a[1] + a[a.length - 1];"
    );
    assert_eq!(
        rewritten("var p = function (s, h) {\n  return s - h;\n}(f(), g() - 1);"),
        "var p = f() - (g() - 1);"
    );
    assert_eq!(
        rewritten("var p = function (s, h) {\n  return s ** h;\n}(-a, (b, c));"),
        "var p = (-a) ** (b, c);"
    );
    assert_eq!(
        rewritten("var p = function (s, h) {\n  return s in h;\n}(k, o);"),
        "var p = k in o;"
    );
}

#[test]
fn a_wrapper_that_reorders_or_reuses_its_parameters_is_left_alone() {
    left_alone("var p = function (s, h) {\n  return h + s;\n}(f(), g());");
    left_alone("var p = function (s, h) {\n  return s + s;\n}(f(), g());");
    left_alone("var p = function (s, s2) {\n  return s + t;\n}(f(), g());");
    left_alone("var p = function (s, h) {\n  return s && h;\n}(f(), g());");
}

#[test]
fn a_wrapper_called_with_other_arguments_is_left_alone() {
    left_alone("var p = function (s, h) {\n  return s + h;\n}(f());");
    left_alone("var p = function (s, h) {\n  return s + h;\n}(f(), g(), k());");
    left_alone("var p = function (s, h) {\n  return s + h;\n}(...l);");
    left_alone("var p = function (s, h = 1) {\n  return s + h;\n}(f(), g());");
    left_alone("var p = function (s, ...h) {\n  return s + h;\n}(f(), g());");
    left_alone("var p = function (s, h) {\n  return s + h;\n}?.(f(), g());");
}

#[test]
fn the_pass_is_inert_under_conservative() {
    let alloc = Allocator::default();
    let source = "x = function () {\n  return 1;\n}();";
    assert_eq!(conservative_run(&alloc, source, boxed).trim(), source);
}

#[test]
fn the_pass_is_named_and_declares_its_mode_and_safety() {
    let pass: Box<dyn Pass<'_>> = boxed();
    assert_eq!(pass.name(), "inline-immediate-calls");
    assert!(pass.requires_extended());
    assert_eq!(pass.safety(), Safety::Safe);
}

fn kept_as_call(source: &str) {
    let out = rewritten(source);
    assert!(out.contains("function"), "{source}\n{out}");
}

#[test]
fn a_call_whose_result_v8_names_in_a_message_is_left_alone() {
    kept_as_call("(function () { return 1; })()();");
    kept_as_call("new (function () { return 1; }())();");
    kept_as_call("(function () { return 1; })()`t`;");
    kept_as_call("(function () { return 1; })().x();");
    kept_as_call("(function () { return 1; })()?.x();");
    kept_as_call("new (function () { return 1; }()).x();");
    kept_as_call("(function (s, h) { return s + h; })(1, 2)();");
    kept_as_call("for (var c of function () { return 1; }()) {}");
    kept_as_call("for (var c of function () { return 1; }().x) {}");
    kept_as_call("f(...function () { return 1; }());");
    kept_as_call("x = [...function () { return 1; }()];");
    kept_as_call("function* g() { yield* function () { return 1; }(); }");
    kept_as_call("var { k } = function () { return null; }();");
    kept_as_call("var { k2 } = function (s, h) { return s + h; }(1, 2).x;");
    kept_as_call("var [r] = function () { return 1; }();");
    kept_as_call("({ k } = function () { return null; }());");
    kept_as_call("for (var { k } = function () { return null; }(); ;) break;");
}

#[test]
fn a_call_in_a_value_position_is_still_inlined() {
    assert_eq!(
        rewritten(
            "f(function () {\n  return 1;\n}(), function (s, h) {\n  return s + h;\n}(a, b));"
        ),
        "f(1, a + b);"
    );
    assert_eq!(
        rewritten("var k = function () {\n  return null;\n}();"),
        "var k = null;"
    );
}
