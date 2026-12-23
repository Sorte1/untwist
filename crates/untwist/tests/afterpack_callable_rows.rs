use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const OPQ: &str = "var k = +globalThis.NaN & 7;";

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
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

fn node_equal(label: &str, source: &str) {
    node_equal_in(
        label,
        source,
        &[("default", &default_lane), ("unsafe", &unsafe_lane)],
    );
}

fn quoted_equal(label: &str, source: &str) {
    node_equal_in(label, source, &[("default", &default_lane)]);
    let Some(node) = node_or_skip() else {
        return;
    };
    let wrong = node_rows::quoted_text_mismatches(&node, label, source, ("unsafe", &unsafe_lane));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn node_equal_in(label: &str, source: &str, runs: &[Mode<'_>]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows = [(label.to_string(), source.to_string())];
    let wrong = node_rows::mismatches(&node, &rows, runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn local(body: &str) -> String {
    format!("(() => {{ {OPQ} let f; {body} }})();")
}

#[test]
fn a_binding_assigned_a_function_once_before_the_call_is_callable() {
    let source = local("f = function (a) { return a + 1; }; console.log((k ^ 0 || f)(1));");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains("k ^"), "{code}");
    }
    node_equal("assigned-once.js", &source);
}

#[test]
fn a_call_before_the_assignment_keeps_the_printed_read_in_the_default_lane() {
    let source = local(
        "try { (k ^ 0 || f)(1); } catch (e) { console.log(e.message); } f = function (a) { return a; };",
    );
    assert!(default_lane(&source).contains("k ^"));
    assert!(!unsafe_lane(&source).contains("k ^"));
    quoted_equal("call-before.js", &source);
}

#[test]
fn a_function_assigned_only_on_one_branch_keeps_the_printed_read_in_the_default_lane() {
    let source = local(
        "if (globalThis.go) { f = function (a) { return a; }; } \
         try { (k ^ 0 || f)(1); } catch (e) { console.log(e.message); }",
    );
    assert!(default_lane(&source).contains("k ^"));
    assert!(!unsafe_lane(&source).contains("k ^"));
    quoted_equal("branch.js", &source);
}

#[test]
fn a_top_level_binding_written_through_the_global_object_keeps_the_printed_read_in_the_default_lane(
) {
    let source = format!(
        "var f; (() => {{ {OPQ} f = function (a) {{ return a; }}; globalThis.f = 5; \
         try {{ (k ^ 0 || f)(1); }} catch (e) {{ console.log(e.message); }} }})();"
    );
    assert!(default_lane(&source).contains("k ^"));
    assert!(!unsafe_lane(&source).contains("k ^"));
    quoted_equal("global-write.js", &source);
}

#[test]
fn a_top_level_binding_assigned_once_is_callable_under_unsafe_only() {
    let source = format!(
        "var f; (() => {{ {OPQ} f = function (a) {{ return a + 1; }}; globalThis.f = f; console.log((k ^ 0 || f)(1)); }})();"
    );
    assert!(!unsafe_lane(&source).contains("k ^"));
    assert!(default_lane(&source).contains("k ^"));
    node_equal("top-level.js", &source);
}

#[test]
fn a_global_built_in_named_by_a_constant_key_is_callable_once_built_ins_are_unpatched() {
    let source = format!(
        "(() => {{ {OPQ} const I = \"String\"; console.log((k ^ 0, globalThis[I])(42)); }})();"
    );
    assert!(!unsafe_lane(&source).contains("k ^"));
    assert!(!default_lane(&source).contains("k ^"));
    node_equal("constant-key.js", &source);
}

#[test]
fn a_built_in_method_of_an_array_literal_is_callable_once_built_ins_are_unpatched() {
    let source = format!(
        "(() => {{ {OPQ} const I = \"map\"; const J = \"join\"; console.log([k ^ 0, 1][I]((x) => x + 1)[J]()); }})();"
    );
    assert!(!unsafe_lane(&source).contains("k ^"));
    assert!(!default_lane(&source).contains("k ^"));
    node_equal("array-method.js", &source);
}

#[test]
fn a_patched_built_in_keeps_the_printed_read_in_the_default_lane() {
    for (label, patch, call) in [
        (
            "patched-constant-key.js",
            "globalThis.String = 5;",
            "const I = \"String\"; console.log((k ^ 0, globalThis[I])(42));",
        ),
        (
            "patched-array-method.js",
            "Array.prototype.map = 5;",
            "const I = \"map\"; console.log([k ^ 0, 1][I]((x) => x + 1));",
        ),
    ] {
        let source = format!(
            "(() => {{ {OPQ} {patch} try {{ {call} }} catch (e) {{ console.log(e.message); }} }})();"
        );
        assert!(default_lane(&source).contains("k ^"), "{label}");
        node_equal_in(label, &source, &[("default", &default_lane)]);
    }
}

#[test]
fn a_helper_behind_a_literal_sequence_binds_its_parameters_from_every_call() {
    let source =
        local("const h = (0, (c) => (k ^ 0 || c)()); console.log(h(() => 3), h(() => 4));");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains("k ^"), "{code}");
    }
    node_equal("sequence-helper.js", &source);
}

#[test]
fn a_helper_behind_a_literal_sequence_called_with_a_number_keeps_the_printed_read() {
    let source = local(
        "const h = (0, (c) => (k ^ 0 || c)()); console.log(h(() => 3)); \
         try { h(5); } catch (e) { console.log(e.message); }",
    );
    assert!(default_lane(&source).contains("k ^"));
    quoted_equal("sequence-helper-number.js", &source);
}

const TRIES: &str = "try { (k ^ 0 || c)(\"a\"); console.log(\"ok\"); } \
     catch (e) { console.log(e.message); }";

#[test]
fn a_function_that_escapes_through_its_own_name_and_runs_again_keeps_the_printed_read() {
    for (label, body) in [
        (
            "named-iife.js",
            format!("(function r(c) {{ later = r; {TRIES} }})(globalThis.RegExp); later(5);"),
        ),
        (
            "named-sequence-helper.js",
            format!("const h = (0, function r(c) {{ later = r; {TRIES} }}); h(() => 1); later(5);"),
        ),
        (
            "escaping-sequence-helper.js",
            format!("const h = (0, (c) => {{ later = h; {TRIES} }}); h(() => 1); later(5);"),
        ),
        (
            "callee-iife.js",
            format!("(function (c) {{ later = arguments.callee; {TRIES} }})(() => 1); later(5);"),
        ),
    ] {
        let source = local(&format!("let later; {body}"));
        let code = default_lane(&source);
        assert!(code.contains("k ^"), "{label}: {code}");
        quoted_equal(label, &source);
    }
}
