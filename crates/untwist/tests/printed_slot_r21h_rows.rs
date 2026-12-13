use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const PRELUDE: &str = "var u, v, o = {}, n = null; function g() { return o; } function F() {}";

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

fn node_equal(rows: &[(&str, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let rows: Vec<(String, String)> = rows
        .iter()
        .map(|(label, source)| (label.to_string(), source.clone()))
        .collect();
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn lines_equal(lines: &[&str]) {
    let rows: Vec<(&str, String)> = lines.iter().map(|line| (*line, caught(line))).collect();
    node_equal(&rows);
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
fn a_folded_callee_keeps_its_text_when_the_call_result_is_printed() {
    lines_equal(&[
        "(1 ? g : 0)()();",
        "(1 ? function(){ return o } : 0)().c();",
        "(0 || g)().c();",
        "var {q} = (1 ? F : 0)();",
        "[...(1 ? g : 0)()];",
        "for (const q of (1 ? F : v)());",
        "new ((1 ? g : 0)());",
        "(1 ? g : v)`a`.c();",
    ]);
}

#[test]
fn a_folded_callee_whose_result_is_not_printed_still_folds() {
    for line in ["(1 ? g : 0)();", "(1 ? g : 0)().c;", "(1 ? g : v)`a`;"] {
        let source = caught(line);
        for code in [default_lane(&source), unsafe_lane(&source)] {
            assert!(!code.contains("1 ?"), "{line}\n{code}");
        }
    }
}

#[test]
fn an_afterpack_logical_callee_keeps_its_text_under_a_member_call() {
    let source = "(() => { var K = +globalThis.NaN & 7; var o = {}; function g() { return o; } const a = () => o; try { (K ^ 1 ? g : a)().c(); } catch (e) { console.log(e.message); } })();";
    node_equal(&[("afterpack-callee.js", source.to_string())]);
}

#[test]
fn import_sources_update_arguments_and_assignment_targets_are_printed() {
    lines_equal(&[
        "import((1 ? \"node:fs\" : v)).c();",
        "(++o[(1 ? \"a\" : v)]).c();",
        "(o[(1 ? \"a\" : v)]++).c();",
        "(o[(1 ? \"a\" : v)] = u)();",
        "((1 ? o : v).a = u)();",
        "((1 ? o : v).a += 1).c();",
        "((1 ? o : v).zz ??= u)();",
        "([o[(1 ? \"a\" : v)]] = [1])();",
        "([...o[(1 ? \"a\" : v)]] = [1])();",
        "([o[(1 ? \"a\" : v)] = 2] = [])();",
    ]);
}

#[test]
fn a_block_function_is_not_callable_before_its_block_runs() {
    let sources = [
        "(() => { try { (0 || h)(); } catch (e) { console.log(e.message); } if (1) { function h() {} } })();",
        "(() => { try { (1 ? m : 0)`x`; } catch (e) { console.log(e.message); } switch (1) { case 1: function m() {} } })();",
        "function k() { try { (1 ? g : 0)(); } catch (e) { console.log(e.message); } { function g() {} } }\nk();",
    ];
    let rows: Vec<(&str, String)> = sources
        .iter()
        .map(|source| ("block-function.js", source.to_string()))
        .collect();
    node_equal(&rows);
    let opaque = "(() => { var K = +globalThis.NaN & 7; console.log(\"key\", K); try { (K ^ 0 || g)(); } catch (e) { console.log(e.message); } { function g() {} } })();";
    assert!(default_lane(opaque).contains("K ^"));
    quoted_equal("block-function-opaque.js", opaque);
}

#[test]
fn a_top_level_script_function_rewritten_through_the_global_object_is_not_callable() {
    let sources = [
        "function g() { return 1; }\nglobalThis.g = 5;\ntry { (1 ? g : 0)(); } catch (e) { console.log(e.message); }",
        "var K = +globalThis.NaN & 7;\nfunction g() { return 1; }\nglobalThis.g = 5;\ntry { (K ^ 0 || g)(); } catch (e) { console.log(e.message); }",
    ];
    let rows: Vec<(&str, String)> = sources
        .iter()
        .map(|source| ("global-rewrite.js", source.to_string()))
        .collect();
    node_equal(&rows);
}

#[test]
fn an_exempt_method_call_keeps_its_receiver_when_its_result_is_printed() {
    lines_equal(&[
        "[(1 ? u : v)].map(F).c();",
        "var {q} = [(1 ? n : v)].find(F);",
        "[...[(1 ? n : v)].at(0)];",
        "[(1 ? n : v)].find(F)();",
        "((1 ? \"b\" : \"c\") + \"a\").split(\"\").c();",
        "var {q} = (1 ? \"b\" : \"c\").at(7);",
        "(1 ? \"b\" : \"c\").match(/z/)();",
        "new ((1 ? \"b\" : \"c\").trim());",
        "[(1 ? u : v)].map(F).join(\",\")();",
        "[...\"ab\".match((1 ? /z/ : v))];",
        "[...(1 ? \"b\" : \"c\").match(/z/)];",
        "(1 ? \"b\" : \"c\").trim().c();",
    ]);
}

#[test]
fn an_exempt_method_call_whose_result_is_not_printed_still_folds_under_unsafe() {
    for line in [
        "[(1 ? u : v)].map(F);",
        "(1 ? \"b\" : \"c\").trim().length;",
        "[(1 ? u : v)].map(F).join(\",\");",
        "(1 ? \"b\" : \"c\").trim().toUpperCase().c;",
        "var [q] = [(1 ? u : v)].filter(F);",
    ] {
        let code = unsafe_lane(&caught(line));
        assert!(!code.contains("1 ?"), "{line}\n{code}");
    }
}

#[test]
fn an_object_merge_keeps_a_symbol_member_that_is_not_a_symbol() {
    let source = "function f() {\n  try {\n    var o = {};\n    o.a = 1;\n    o[Symbol.prototype] = function () { return 1; };\n    o.b = 2;\n  } catch (e) { console.log(e.constructor.name); }\n  return JSON.stringify(o);\n}\nconsole.log(f());";
    node_equal(&[("symbol-prototype.js", source.to_string())]);
    for name in ["prototype", "for", "keyFor", "length", "name"] {
        let source = source.replace("Symbol.prototype", &format!("Symbol.{name}"));
        let code = unsafe_lane(&source);
        assert!(
            code.contains(&format!("o[Symbol.{name}] =")),
            "{name}\n{code}"
        );
    }
}

#[test]
fn an_object_merge_still_takes_a_well_known_symbol_key() {
    let source = "function f() {\n  var o = {};\n  o.a = 1;\n  o[Symbol.iterator] = function () { return 1; };\n  o.b = 2;\n  return o;\n}\nconsole.log(Object.keys(f()));";
    let code = unsafe_lane(source);
    assert!(!code.contains("o.a = 1"), "{code}");
}
