use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const OPQ: &str = "var K = +globalThis.NaN & 7; globalThis.console.log(\"key\", K);";
const AP: &str = "const U = [][0]; const C = {}; const B = {}; \
const each = (o, step) => { for (const v of o) { const s = step(v); if (s !== U && s !== C) { if (s === B) { break; } return s; } } return U; };";
const DECODER: &str = "(An) => An.split(\"\").map((c) => P(c.charCodeAt(0) + 1)).join(\"\")";

fn wrapped(body: &str) -> String {
    format!("(() => {{ {OPQ} {body} }})();")
}

fn enveloped(body: &str) -> String {
    format!(
        "((P) => {{ ((G8) => {{ ((Q) => {{ {body} }})(globalThis); }})({DECODER}); }})(\"\"[\"constructor\"][\"fromCharCode\"]);"
    )
}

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

fn both_lanes(source: &str) -> [String; 2] {
    [default_lane(source), unsafe_lane(source)]
}

fn node_equal(label: &str, source: &str) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let rows = [(label.to_string(), source.to_string())];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn quoted_equal(label: &str, source: &str) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows = [(label.to_string(), source.to_string())];
    let runs: [Mode<'_>; 1] = [("default", &default_lane)];
    let mut wrong = node_rows::mismatches(&node, &rows, &runs);
    wrong.extend(node_rows::quoted_text_mismatches(
        &node,
        label,
        source,
        ("unsafe", &unsafe_lane),
    ));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_site_in_a_later_switch_case_than_its_helpers_keeps_the_call() {
    let source = wrapped(&format!(
        "try {{ switch (K) {{ case 1: {AP} break; case 0: each([1, 2], (x) => {{ console.log(x); return U; }}); }} }} \
         catch (e) {{ console.log(e.name); }}"
    ));
    for code in both_lanes(&source) {
        assert!(code.contains("each("), "{code}");
    }
    node_equal("later-case.js", &source);
}

#[test]
fn a_function_declared_in_a_later_switch_case_keeps_the_call() {
    let source = wrapped(&format!(
        "try {{ switch (K) {{ case 1: {AP} break; case 0: f(); function f() {{ each([1, 2], (x) => {{ console.log(x); return U; }}); }} }} }} \
         catch (e) {{ console.log(e.name); }}"
    ));
    for code in both_lanes(&source) {
        assert!(code.contains("each("), "{code}");
    }
    node_equal("later-case-function.js", &source);
}

#[test]
fn an_assignment_that_throws_before_the_helpers_keeps_the_call() {
    let source = wrapped(&format!(
        "let leak; \
         try {{ (() => {{ const c = 1; leak = () => f; c = 2; {AP} function f() {{ each([1, 2], (x) => {{ console.log(x); return U; }}); }} }})(); }} \
         catch (e) {{ console.log(e.name); }} \
         try {{ leak()(); }} catch (e) {{ console.log(e.name); }}"
    ));
    for code in both_lanes(&source) {
        assert!(code.contains("each("), "{code}");
    }
    node_equal("throwing-assignment.js", &source);
}

#[test]
fn a_declaration_that_writes_the_binding_keeps_the_printed_read_in_the_default_lane() {
    for write in [
        "var f = 5;",
        "for (var f in { a: 1 });",
        "for (var f of [5]);",
        "var { f } = { f: 5 };",
    ] {
        let source = format!(
            "(() => {{ var k = +globalThis.NaN & 7; f = function (a) {{ return a; }}; {write} \
             try {{ (k ^ 0 || f)(1); }} catch (e) {{ console.log(e.message); }} }})();"
        );
        for code in [default_lane(&source)] {
            assert!(code.contains("k ^"), "{write}\n{code}");
        }
        quoted_equal("declared-write.js", &source);
    }
}

#[test]
fn a_parameter_rewritten_through_arguments_keeps_the_printed_read_in_the_default_lane() {
    let source = "(function (f) { var k = +globalThis.NaN & 7; f = function (a) { return a; }; arguments[0] = 5; \
                  try { (k ^ 0 || f)(1); } catch (e) { console.log(e.message); } })(0);";
    for code in [default_lane(source)] {
        assert!(code.contains("k ^"), "{code}");
    }
    quoted_equal("arguments-write.js", source);
}

#[test]
fn a_top_level_binding_the_global_object_may_write_keeps_the_printed_read_in_the_default_lane() {
    for (head, write) in [
        ("var g = this;", "g.f = 5;"),
        ("", "(function () { var f = 5; globalThis.f = f; })();"),
        ("", "[this.f] = [5];"),
        ("", "globalThis.globalThis.f = 5;"),
    ] {
        let source = format!(
            "var f; {head} (() => {{ var k = +globalThis.NaN & 7; f = function (a) {{ return a + 1; }}; {write} \
             try {{ console.log((k ^ 0 || f)(1)); }} catch (e) {{ console.log(e.message); }} }})();"
        );
        assert!(default_lane(&source).contains("k ^"), "{write}");
        quoted_equal("global-reach.js", &source);
    }
}

#[test]
fn the_source_of_an_object_pattern_keeps_its_printed_text_in_the_default_lane() {
    for statement in [
        "const { a } = (K ^ 0 || u);",
        "const {} = (K ^ 0 || u);",
        "var a; ({ a } = (K ^ 0 || u));",
        "var a; [{ a } = (K ^ 0 || u)] = [];",
        "const { a } = o[K ^ 0 || \"x\"];",
        "const { a } = (K ^ 0 || null);",
    ] {
        let source = format!(
            "(() => {{ var K = +globalThis.NaN & 7; var u; var o = {{}}; \
             try {{ {statement} }} catch (e) {{ console.log(e.message); }} }})();"
        );
        for code in [default_lane(&source)] {
            assert!(code.contains("K ^"), "{statement}\n{code}");
        }
        quoted_equal("object-pattern.js", &source);
    }
}

#[test]
fn a_copy_chain_destructured_by_an_object_pattern_behaves_like_node() {
    let source = wrapped(
        "var u; try { const { a } = ((r, s) => { r = u; s = r; return s; })(); } \
         catch (e) { console.log(e.message); }",
    );
    node_equal("copy-chain-pattern.js", &source);
}

fn printed_by(source: &str) -> Option<String> {
    let node = node_or_skip()?;
    let dir = tempfile::tempdir().unwrap();
    Some(node_rows::printed(&node, dir.path(), source).unwrap())
}

#[test]
fn a_failing_call_through_the_global_parameter_throws_the_same_error_at_the_same_point() {
    for call in [
        "Q.note2((Q.console.log(\"argument\"), G8(\"gdkkn\")))",
        "new Q.note2((Q.console.log(\"argument\"), G8(\"gdkkn\")))",
        "Q.note2`${(Q.console.log(\"argument\"), 1)}`",
        "Q.console.log(...Q.note2)",
        "Q.note2.deep(Q.console.log(\"argument\"))",
    ] {
        let source = enveloped(&format!(
            "Q.console.log(\"before\", G8(\"gdkkn\")); try {{ {call}; Q.console.log(\"after\"); }} \
             catch (e) {{ Q.console.log(e.constructor === Q.TypeError, e.name); }} Q.console.log(\"end\");"
        ));
        for code in both_lanes(&source) {
            assert!(code.contains("globalThis.note2"), "{call}\n{code}");
        }
        node_equal("global-throw.js", &source);
    }
}

#[test]
fn an_engine_message_quotes_global_this_for_the_global_parameter() {
    let source = enveloped(
        "try { Q.note2(G8(\"gdkkn\")); } catch (e) { Q.console.log(e.name, e.message); }",
    );
    let Some(before) = printed_by(&source) else {
        return;
    };
    assert!(
        before.contains("TypeError Q.note2 is not a function"),
        "{before}"
    );
    for code in both_lanes(&source) {
        let after = printed_by(&code).unwrap();
        assert_eq!(
            after,
            before.replace("Q.note2", "globalThis.note2"),
            "{code}"
        );
    }
}
