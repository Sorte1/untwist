use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const OPQ: &str = "var K = +globalThis.NaN & 7; globalThis.console.log(\"key\", K);";
const AP: &str = "const U = [][0]; const C = {}; const B = {}; \
const each = (o, step) => { for (const v of o) { const s = step(v); if (s !== U && s !== C) { if (s === B) { break; } return s; } } return U; };";
const DECODER: &str = "(An) => An.split(\"\").map((c) => P(c.charCodeAt(0) + 1)).join(\"\")";
const SITE: &str = "each([1, 2], (x) => { console.log(x); return U; });";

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
fn a_site_in_a_function_declared_in_the_helpers_switch_case_keeps_the_call() {
    for switch in [
        format!("case 0: f(); break; case 1: {AP} function f() {{ {SITE} }}"),
        format!("case 1: {AP} function f() {{ {SITE} }} break; case 0: f();"),
        format!("case 0: f(); break; case 1: {AP} var w = 1; function f() {{ {SITE} }}"),
        format!("case f(): break; case 1: {AP} function f() {{ {SITE} }}"),
    ] {
        let source = wrapped(&format!(
            "try {{ switch (K) {{ {switch} }} }} catch (e) {{ console.log(e.name); }}"
        ));
        for code in both_lanes(&source) {
            assert!(code.contains("each("), "{switch}\n{code}");
        }
        node_equal("switch-case-function.js", &source);
    }
}

#[test]
fn a_site_in_a_function_declared_in_a_block_still_becomes_a_loop() {
    let source = wrapped(&format!("{{ {AP} function f() {{ {SITE} }} f(); }}"));
    for code in both_lanes(&source) {
        assert!(!code.contains("each("), "{code}");
    }
    node_equal("block-function.js", &source);
}

#[test]
fn a_string_method_that_hands_its_work_to_the_argument_keeps_the_printed_callee() {
    for call in [
        "G8(\"gdkkn\").split({ [Q.Symbol.split]() { return 5; } }).map((x) => x)",
        "G8(\"gdkkn\").replace({ [Q.Symbol.replace]() { return 5; } }, \"\").slice(1)",
        "G8(\"gdkkn\").replaceAll({ [Q.Symbol.replace]() { return 5; } }, \"\").slice(1)",
        "G8(\"gdkkn\").match({ [Q.Symbol.match]() { return 5; } }).map((x) => x)",
        "G8(\"gdkkn\").match(r).map((x) => x)",
        "G8(\"gdkkn\").split(s).map((x) => x)",
        "\"a,b\".split({ [Q.Symbol.split]() { return 5; } })[G8(\"l`o\")]((x) => x)",
        "G8(\"gdkkn\").split(RD(s)).map((x) => x)",
    ] {
        let source = enveloped(&format!(
            "const RD = ((rc) => ((p, f) => rc(p, f)))(globalThis.RegExp); \
             const r = /l/; r.exec = () => ({{}}); const s = /l/; s[Q.Symbol.split] = () => 5; \
             try {{ Q.console.log({call}); }} catch (e) {{ Q.console.log(e.message); }}"
        ));
        node_equal("delegating-method.js", &source);
    }
}

#[test]
fn a_string_method_with_a_plain_argument_still_types_its_result() {
    let source = enveloped(
        "Q.console.log(G8(\"gdkkn\").split(\"\").map((x) => x).join(), \
         G8(\"gdkkn\").split(/l/).map((x) => x).join(), G8(\"gdkkn\").replace(\"l\", \"L\").slice(1), \
         G8(\"gdkkn\").split().map((x) => x).join(), G8(\"gdkkn\").match(G8(\"k\")).map((x) => x).join());",
    );
    for code in both_lanes(&source) {
        assert!(!code.contains("G8("), "{code}");
    }
    node_equal("plain-pattern.js", &source);
}

#[test]
fn a_string_method_given_a_fresh_regexp_from_a_forwarding_maker_still_types_its_result() {
    for maker in [
        "((rc) => ((p, f) => rc(p, f)))(globalThis.RegExp)",
        "([((rc) => ((p, f) => rc([p][0], f)))(globalThis.RegExp)] || [0])[0]",
        "((rc) => 0 || ((p, f) => (0, (false && [p] || [0 || rc])[0])(p, f)))(globalThis.RegExp)",
    ] {
        let source = enveloped(&format!(
            "const RD = {maker}; const m = \"match\"; const y = \"slice\"; \
             Q.console.log(G8(\"0/1\")[m](RD(\"(\\\\d)\"))[y](1).join());"
        ));
        let code = unsafe_lane(&source);
        assert!(!code.contains("G8("), "{code}");
        node_equal("regexp-maker.js", &source);
    }
}

#[test]
fn the_opaque_fold_keeps_a_callee_typed_by_a_delegating_split_in_the_default_lane() {
    let source = "(() => { var K = +globalThis.NaN & 7; \
                  try { (K ^ 0 || \"a,b\".split({ [Symbol.split]() { return 5; } }).map)((x) => x); } \
                  catch (e) { console.log(e.message); } })();";
    for code in [default_lane(source)] {
        assert!(code.contains("K ^"), "{code}");
    }
    quoted_equal("opaque-split.js", source);
}

#[test]
fn a_top_level_binding_the_global_object_may_reach_by_other_routes_keeps_the_printed_read_in_the_default_lane(
) {
    for (head, write) in [
        ("", "class A { [(this.f = 5, \"m\")]() {} }"),
        ("", "class A extends (this.f = 5, Object) {}"),
        (
            "function setF() { \"use strict\"; this.f = 5; }",
            "globalThis.setF();",
        ),
        (
            "function setF() { \"use strict\"; this.f = 5; }",
            "this.setF();",
        ),
        (
            "class M { m() { this.f = 5; } } globalThis.m = M.prototype.m;",
            "globalThis.m();",
        ),
        ("", "globalThis.valueOf().f = 5;"),
        ("", "this.valueOf().f = 5;"),
        ("", "globalThis[\"valueOf\"]().f = 5;"),
    ] {
        let source = format!(
            "{head} var f; (() => {{ var k = +globalThis.NaN & 7; f = function (a) {{ return a + 1; }}; {write} \
             try {{ console.log((k ^ 0 || f)(1)); }} catch (e) {{ console.log(e.message); }} }})();"
        );
        assert!(default_lane(&source).contains("k ^"), "{write}");
        quoted_equal("global-reach.js", &source);
    }
}

#[test]
fn a_top_level_binding_beside_plain_global_calls_still_folds() {
    let source = "var f; (() => { var k = +globalThis.NaN & 7; f = function (a) { return a + 1; }; \
                  globalThis.parseInt(\"1\"); class A { m() { return this; } } \
                  try { console.log((k ^ 0 || f)(1)); } catch (e) { console.log(e.message); } })();";
    assert!(
        !unsafe_lane(source).contains("k ^"),
        "{}",
        unsafe_lane(source)
    );
}

#[test]
fn a_global_parameter_written_in_a_class_key_keeps_the_parameter() {
    for write in [
        "class A { [(this.globalThis = { console: Q.console, tag: \"fake\" }, \"m\")]() {} }",
        "class A { [(delete this.globalThis, \"m\")]() {} }",
    ] {
        let source = enveloped(&format!(
            "{write} try {{ Q.console.log(G8(\"gdkkn\"), Q.tag, typeof Q.Array); }} \
             catch (e) {{ Q.console.log(e.message); }}"
        ));
        for code in both_lanes(&source) {
            assert!(code.contains("(globalThis)"), "{write}\n{code}");
        }
    }
}

#[test]
fn a_conditional_in_a_printed_position_keeps_its_text() {
    for statement in [
        "(0 ? 1 : u)();",
        "(K ? 1 : u)();",
        "new (K ? 1 : u)();",
        "[...(K ? 1 : u)];",
        "(K ? 1 : o).x();",
        "const { a } = (K ? 1 : u);",
        "({ a } = (K ? 1 : u));",
        "for (const x of (K ? 1 : u));",
    ] {
        let source = wrapped(&format!(
            "var u, o = {{}}, a; try {{ {statement} }} catch (e) {{ console.log(e.message); }}"
        ));
        for code in both_lanes(&source) {
            assert!(code.contains(" ? "), "{statement}\n{code}");
        }
        node_equal("printed-conditional.js", &source);
    }
}

#[test]
fn a_conditional_that_picks_a_function_still_folds_as_a_callee() {
    let source = wrapped(
        "function g() { console.log(\"g\"); } (K ? 1 : g)(); (0 ? 1 : function () { console.log(\"h\"); })();",
    );
    for code in both_lanes(&source) {
        assert!(!code.contains(" ? "), "{code}");
    }
    node_equal("callable-conditional.js", &source);
}

#[test]
fn a_logical_in_a_printed_position_keeps_its_text() {
    for (statement, kept) in [
        ("(0 || u)();", "||"),
        ("(1 && u)();", "&&"),
        ("(1 || u)();", "||"),
        ("(K || u)();", "||"),
        ("new (0 || u)();", "||"),
        ("(0 || u)``;", "||"),
        ("[...(1 && u)];", "&&"),
        ("(0 || o).x();", "||"),
        ("o[0 || \"b\"]();", "||"),
        ("const { a } = (0 || u);", "||"),
        ("({ a } = (1 && u));", "&&"),
        ("for (const x of (0 || u));", "||"),
        ("(0 || (0 ? 1 : u))();", " ? "),
        ("((o && 1) && u)();", "&& 1"),
        ("new (1 ? () => 1 : u)();", " ? "),
        ("new (0 || async function () {})();", "||"),
    ] {
        let source = wrapped(&format!(
            "var u, o = {{}}, a; try {{ {statement} }} catch (e) {{ console.log(e.message); }}"
        ));
        for code in both_lanes(&source) {
            assert!(code.contains(kept), "{statement}\n{code}");
        }
        node_equal("printed-logical.js", &source);
    }
}

#[test]
fn a_logical_that_picks_a_function_still_folds_as_a_callee() {
    let source = wrapped(
        "function g() { console.log(\"g\"); } (0 || g)(); (1 && function () { console.log(\"h\"); })(); \
         new (0 || function () { console.log(\"n\"); })(); var u; console.log((0 || u) === u);",
    );
    for code in both_lanes(&source) {
        assert!(!code.contains("||") && !code.contains("&&"), "{code}");
    }
    node_equal("callable-logical.js", &source);
}

#[test]
fn a_strict_function_that_writes_global_this_through_its_this_keeps_the_parameter() {
    for (writer, call) in [
        ("Q.w = function () { \"use strict\"; this.globalThis = { console: Q.console, tag: \"fake\" }; };", "Q.w();"),
        ("Q.w = function () { \"use strict\"; delete this.globalThis; };", "Q.w();"),
        ("Q.w = function () { \"use strict\"; this[\"globalThis\"] = { console: Q.console, tag: \"fake\" }; };", "Q[\"w\"]();"),
        ("Q.w = function () { \"use strict\"; this.globalThis = { console: Q.console, tag: \"fake\" }; };", "globalThis.w``;"),
        ("Q.w = class { static m() { this.globalThis = { console: Q.console, tag: \"fake\" }; } }.m;", "Q.w();"),
        ("var w = function () { \"use strict\"; this.globalThis = { console: Q.console, tag: \"fake\" }; };", "w.call(Q);"),
    ] {
        let source = enveloped(&format!(
            "{writer} {call} try {{ Q.console.log(G8(\"gdkkn\"), Q.tag, typeof Q.Array); }} \
             catch (e) {{ Q.console.log(e.message); }}"
        ));
        for code in both_lanes(&source) {
            assert!(code.contains("(globalThis)"), "{writer} {call}\n{code}");
        }
        node_equal("strict-global-member.js", &source);
    }
}

#[test]
fn the_opaque_fold_picks_a_callable_logical_callee() {
    let source = wrapped(
        "const each = (o, step) => { for (const v of o) { (K ^ K || step)(v); } }; \
         each([1, 2], (x) => { console.log(x); });",
    );
    let code = unsafe_lane(&source);
    assert!(code.contains("step(v)") && !code.contains("||"), "{code}");
    node_equal("opaque-logical-callee.js", &source);
}
