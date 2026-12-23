use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, script_mismatches, Mode};

const UNSET: &str = "var u, o = {};";

const WRAPPERS: [&str; 14] = [
    r#"if (!u) @;"#,
    r#"if (u) ; else @;"#,
    r#"u || @;"#,
    r#"!u && @;"#,
    r#"u ? 0 : @;"#,
    r#"!u ? @ : 0;"#,
    r#"for (var i = 0; i < 1; i++) @;"#,
    r#"while (!u) @;"#,
    r#"do @; while (u);"#,
    r#"for (var i in { a: 1 }) @;"#,
    r#"for (var i of [1]) @;"#,
    r#"if (!u) if (!u) @;"#,
    r#"(function (p) { if (p === void 0) p = @; return p; })();"#,
    r#"for (var w = [], i = 0; i < 1; i++) w.push(@);"#,
];

const READS: [&str; 4] = [r#"v.a()"#, r#"new v.a()"#, r#"[...v.a]"#, r#"v.a.m()"#];

const SPREAD_ARRAYS: [&str; 9] = [
    r#"[...[`a${"b"}`]].m();"#,
    r#"[...["a" + "b" + u]].m();"#,
    r#"[...[o.x, `a${"b"}`]].m();"#,
    r#"new [...[`a${"b"}`]]();"#,
    r#"[...[...["a" + "b"]]].m();"#,
    r#"[...[void 0]].m();"#,
    r#"[...[u != null ? u : o]].m();"#,
    r#"[...["a".concat(u, "b")]].m();"#,
    r#"[`a${"b"}`].m();"#,
];

const ELSE_CONDITIONALS: [&str; 7] = [
    r#"(u ? 1 : u == null ? void 0 : u.q)();"#,
    r#"new (u ? 1 : u != null ? u : o)();"#,
    r#"var { q } = u ? 1 : u == null ? void 0 : u.q;"#,
    r#"[...(u ? 1 : u !== null && u !== void 0 ? u : o)];"#,
    r#"o[u ? 1 : u != null ? u : o]();"#,
    r#"[u ? 1 : u != null ? u : o].m();"#,
    r#"(u ? 1 : u ? 2 : u == null ? void 0 : u.q)();"#,
];

const ITERATED_KEYS: [&str; 4] = [
    r#"for (var q of { ["a"]: 1 });"#,
    r#"for (var q of (u, { ["a"]: 1 }));"#,
    r#"for (var q of u || { ["a"]: 1 });"#,
    r#"for (var q of { ["a"]: 1, b: 2 });"#,
];

const NULLABLE: [&str; 10] = [
    r#"("a" + "b").match(/z/)"#,
    r#"(u ? 1 : "b").match(/z/)"#,
    r#"/z/.exec("a" + "b")"#,
    r#"["a" + "b"].at(9)"#,
    r#"["a" + "b"].find((q) => 0)"#,
    r#"["a" + "b"].slice(1).pop()"#,
    r#"["a" + "b"].slice(1).shift()"#,
    r#"Object.getPrototypeOf(Object["proto" + "type"])"#,
    r#"Symbol.keyFor(Symbol["iter" + "ator"])"#,
    r#"("a" + "b").match(/a/).groups"#,
];

const NULLABLE_PLACES: [&str; 14] = [
    "[...@];",
    "[...[...@]];",
    "[...[...@]].m();",
    "f(...@);",
    "f(...[...@]);",
    "new f(...[...@]);",
    "@();",
    "@.m();",
    "@.x.y;",
    "[...@].m();",
    "[1, ...@].join();",
    "for (var q of [...@]);",
    "var { q } = [...@][0];",
    "o[[...@]]();",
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

#[test]
fn an_object_read_in_a_statement_a_pass_built_keeps_its_text() {
    let lines: Vec<String> = WRAPPERS
        .iter()
        .flat_map(|wrapper| READS.iter().map(|read| wrapper.replace('@', read)))
        .collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    lines_equal("var u, v = { a: 5, b: 0 }; v.b;", &lines);
    lines_equal("var u, v = { a: 5, b: 0 };", &lines);
}

#[test]
fn an_array_spread_into_a_quoted_array_keeps_its_text() {
    lines_equal(UNSET, &SPREAD_ARRAYS);
    lines_equal("var u, v = { a: 5, b: 0 }; v.b;", &["[...[v.a]].m();"]);
}

#[test]
fn a_built_in_result_that_may_be_missing_keeps_its_text() {
    let lines: Vec<String> = NULLABLE
        .iter()
        .flat_map(|value| {
            NULLABLE_PLACES
                .iter()
                .map(|place| place.replace('@', value))
        })
        .collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    lines_equal("var u, o = {}; function f() {}", &lines);
}

#[test]
fn a_conditional_in_the_else_branch_of_a_quoted_one_stays() {
    lines_equal(UNSET, &ELSE_CONDITIONALS);
}

#[test]
fn a_computed_key_of_an_iterated_object_stays() {
    lines_equal(UNSET, &ITERATED_KEYS);
}

#[test]
fn the_same_rewrites_still_fire_where_no_message_quotes_them() {
    let source = "(() => { var u = g(), v = { a: 5, b: 0 }; if (!u) f(v.a, v.b); \
                  f(u ? 1 : u == null ? void 0 : u.q); f({ [\"a\"]: 1 }); f([...[\"a\" + \"b\"]]); })();";
    for code in [default_lane(source), unsafe_lane(source)] {
        for gone in ["v.a", "void 0", "[\"a\"]", "\"b\""] {
            assert!(!code.contains(gone), "{gone}\n{code}");
        }
    }
}

#[test]
fn a_settled_test_in_an_else_branch_is_still_folded_in_a_callee() {
    let source = "(() => { var u = g(), w = h(); (u ? 1 : true ? w : 3)(); })();";
    for code in [default_lane(source), unsafe_lane(source)] {
        assert!(!code.contains("true"), "{code}");
    }
}

fn beside(first: &str, second: &str) -> [Vec<String>; 2] {
    let (first, second) = (first.to_string(), second.to_string());
    [vec![first.clone(), second.clone()], vec![second, first]]
}

fn many(scripts: &[String], unsafe_transforms: bool) -> Vec<String> {
    let sources: Vec<&str> = scripts.iter().map(String::as_str).collect();
    Pipeline::new(Options {
        unsafe_transforms,
        unpack: false,
        ..Options::default()
    })
    .run_many(&sources)
    .codes
}

#[test]
fn quoted_text_stays_beside_another_script() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let reads = WRAPPERS
        .iter()
        .map(|wrapper| wrapper.replace('@', "v.a()"))
        .map(|line| caught("var u, v = { a: 5, b: 0 }; v.b;", &line));
    let others =
        [SPREAD_ARRAYS[0], ELSE_CONDITIONALS[0], ITERATED_KEYS[0]].map(|line| caught(UNSET, line));
    let shared = (
        "var u, v = { a: 5, b: 0 }; function go() { try { if (!u) v.a(); } catch (e) { console.log(e.message); } }".to_string(),
        "go(); v = { a: 6 }; go();",
    );
    let mut rows: Vec<Vec<String>> = reads
        .chain(others)
        .flat_map(|program| beside(&program, "var u = 0, v = { a: 7 }; console.log(v.a);"))
        .collect();
    rows.extend(beside(&shared.0, shared.1));
    for unsafe_transforms in [false, true] {
        let wrong = script_mismatches(&node, &rows, &|scripts| many(scripts, unsafe_transforms));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
