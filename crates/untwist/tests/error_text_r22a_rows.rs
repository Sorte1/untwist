use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const LITERALS: &str = "var u, o = {}, v = { a: 5, b: 0 };";
const KEPT_IN_USE: &str = "var u, o = {}, v = { a: 5, b: 0 }; v.b;";

const QUOTED_OBJECT_READS: [&str; 9] = [
    "[...v.a, ...v.b];",
    "[...(v.a, v.a)];",
    "[...!v.a && !v.b];",
    "[...v[\"a\"]];",
    "v.a();",
    "new v.a();",
    "v.a``;",
    "for (const x of v.a);",
    "var { q } = v.a.z;",
];

const QUOTED_REWRITES: [&str; 28] = [
    "(!(u && o))();",
    "(1 == u)();",
    "o[1 == u]();",
    "(typeof u == \"undefined\")();",
    "(typeof u > \"u\")();",
    "Math.pow(u, 2)();",
    "(u = u ** 2)();",
    "(`a${\"b\"}${u}`)();",
    "\"a\".concat(u, \"b\")();",
    "var { q } = u == null ? void 0 : u.a;",
    "new (u == null ? void 0 : u.a)();",
    "[...(u == null ? void 0 : u.a)];",
    "(u == null ? void 0 : u.a).b();",
    "var t; [...t ?? (t = 5)];",
    "(0, u)();",
    "(0, v)(5);",
    "[...(0, Number)(5)];",
    "(u, (function () { return 5; })())();",
    "(!0)();",
    "(!1)();",
    "(1 / 0)();",
    "(-1 / 0)();",
    "(u | 4294967295)();",
    "(!!!u)();",
    "JSON.parse(\"5\")();",
    "for (const x of JSON.parse(\"5\"));",
    "atob(\"YQ==\")();",
    "[...(u, unescape(\"%41\"))]();",
];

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

fn caught(prelude: &str, line: &str) -> String {
    format!("(() => {{ {prelude} try {{ {line} }} catch (e) {{ console.log(e.constructor.name, e.message); }} }})();")
}

fn node_equal(rows: &[(String, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn lines_equal(prelude: &str, lines: &[&str]) {
    let rows: Vec<(String, String)> = lines
        .iter()
        .map(|line| (line.to_string(), caught(prelude, line)))
        .collect();
    node_equal(&rows);
}

fn rewritten(prelude: &str, line: &str, gone: &str) {
    let source = caught(prelude, line);
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains(gone), "{line}\n{code}");
    }
}

#[test]
fn an_object_read_an_engine_message_quotes_keeps_its_text() {
    lines_equal(LITERALS, &QUOTED_OBJECT_READS);
    lines_equal(KEPT_IN_USE, &QUOTED_OBJECT_READS);
}

#[test]
fn an_unminify_rewrite_an_engine_message_quotes_keeps_its_text() {
    lines_equal(LITERALS, &QUOTED_REWRITES);
}

#[test]
fn an_object_read_is_still_inlined_where_no_message_quotes_it() {
    rewritten(LITERALS, "console.log(v.a, v.b);", "v.");
    rewritten(LITERALS, "console.log(v.a); [...v.b];", "log(v.a)");
    rewritten(
        "var v = { s: \"a|b\", t: 1 };",
        "console.log(v.s.split(\"|\"), v.t);",
        "v.s",
    );
    rewritten(
        "var o = { ab: F }, v = { s: \"ab\", t: 1 }; function F() {}",
        "o[v.s](v.t);",
        "v.s",
    );
}

#[test]
fn the_unminify_rewrites_still_fire_where_no_message_quotes_them() {
    rewritten(LITERALS, "console.log(!(u && o));", "!(");
    rewritten(LITERALS, "console.log(1 == u);", "1 ==");
    rewritten(LITERALS, "console.log(typeof u == \"undefined\");", " == ");
    rewritten(LITERALS, "console.log(u == null ? void 0 : u.a);", "null");
    rewritten(LITERALS, "console.log(!0, 1 / 0);", "!0");
    rewritten(
        LITERALS,
        "console.log(atob(\"YXxi\").split(\"|\"));",
        "atob",
    );
    rewritten(LITERALS, "[].concat(1 == u)();", "1 ==");
    rewritten(
        "function f(x) { return x ** x; }",
        "console.log((0, f)(1), (0, f)(2));",
        "(0, f)",
    );
}

#[test]
fn an_object_spread_is_not_a_quoted_position() {
    let source = caught("var extra = { c: 3 };", "console.log({ ...extra, d: 1 });");
    let code = unsafe_lane(&source);
    assert!(!code.contains("...extra"), "{code}");
}

#[test]
fn a_deleted_constant_never_becomes_a_deleted_name() {
    node_equal(&[
        (
            "delete-void.js".to_string(),
            "\"use strict\"; console.log(delete void 0, delete (void 0), delete (1 / 0));"
                .to_string(),
        ),
        (
            "delete-sloppy.js".to_string(),
            "console.log(delete void 0, delete (1 / 0), delete (-1 / 0));".to_string(),
        ),
    ]);
}

#[test]
fn a_replaced_regexp_constructor_keeps_the_receiver_text() {
    let source = "(() => { function F() {} try { \
        RegExp = function () { return { [Symbol.split]: () => 5 }; }; \
        (\"a\" + \"b\").split(new RegExp(\"x\")).map(F); \
        } catch (e) { console.log(e.constructor.name + \": \" + e.message); } })();";
    node_equal(&[("replaced-regexp.js".to_string(), source.to_string())]);
}
