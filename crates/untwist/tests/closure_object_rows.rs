use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const OBJECTS: &str = "simple-es5--object-spread-rest-1.js";

fn fixture(name: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/closure")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn prelude() -> String {
    let text = fixture(OBJECTS);
    let end = text
        .find("var base=")
        .expect("the fixture's program starts with var base=");
    text[..end].to_string()
}

fn program(body: &str) -> String {
    format!("{}\n{body}\n", prelude())
}

fn transformed(unsafe_transforms: bool, text: &str) -> String {
    let options = Options {
        unsafe_transforms,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    Pipeline::new(options).run(text).code().to_string()
}

fn runs_like_node(programs: &[(&str, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs: Vec<(String, String)> = programs
        .iter()
        .map(|(label, text)| (label.to_string(), text.clone()))
        .collect();
    let run_safe = |text: &str| transformed(false, text);
    let run_unsafe = |text: &str| transformed(true, text);
    let modes: [Mode<'_>; 2] = [("default", &run_safe), ("unsafe", &run_unsafe)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn object_spread_and_rest_lose_the_assign_helper_under_unsafe() {
    let code = transformed(true, &fixture(OBJECTS));
    assert!(!code.contains("$jscomp."), "{code}");
    assert!(code.contains("var { a, ...others } = merged"), "{code}");
    assert!(code.contains("  ...base,\n  a: 9\n"), "{code}");
    let nested = transformed(true, &fixture("simple-es5--destructuring-1.js"));
    assert!(!nested.contains("$jscomp."), "{nested}");
    assert!(
        nested.contains("var { x, y: why = 2, z: { deep } = { deep: \"d\" }, ...others } = {"),
        "{nested}"
    );
    let safe = transformed(false, &fixture(OBJECTS));
    assert!(safe.contains("$jscomp.assign)({}, base"), "{safe}");
}

#[test]
fn a_spread_operand_a_getter_may_change_keeps_the_helper() {
    let programs = [
        (
            "rebound operand",
            program("var log=[],g={y:1},a={get x(){log.push(\"x\");g={y:2};return 1}},r=(0,$jscomp.assign)({},a,g);console.log(JSON.stringify(r),log.join());"),
        ),
        (
            "call operand",
            program("var n=0,a={get x(){n++;return n}};function f(){return{n:n}}var r=(0,$jscomp.assign)({},a,f());console.log(JSON.stringify(r));"),
        ),
        (
            "member operand",
            program("var o={p:{y:1}},a={get x(){o.p={y:2};return 1}},r=(0,$jscomp.assign)({},a,o.p);console.log(JSON.stringify(r));"),
        ),
    ];
    for (label, text) in &programs {
        let code = transformed(true, text);
        assert!(code.contains("$jscomp.assign)({}"), "{label}: {code}");
    }
    runs_like_node(&programs);
}

#[test]
fn spread_operands_that_cannot_change_become_one_object() {
    let text = program(
        "var a={x:1,get g(){return 2}},b={y:3},r=(0,$jscomp.assign)({},a,b,{z:4},null,\"hi\",[5],{get h(){return 6}});console.log(JSON.stringify(r));",
    );
    let code = transformed(true, &text);
    assert!(!code.contains("$jscomp.assign"), "{code}");
    assert!(code.contains("z: 4"), "{code}");
    runs_like_node(&[("settled operands", text)]);
}

#[test]
fn deletes_that_do_not_match_the_pattern_keep_the_copy() {
    let programs = [
        (
            "other key",
            program("function f(s){var t=s,a=t.a,c=(0,$jscomp.assign)({},t);delete c.b;var o=c;return a+JSON.stringify(o)}console.log(f({a:1,b:2,c:3}));"),
        ),
        (
            "copy read again",
            program("function f(s){var t=s,a=t.a,c=(0,$jscomp.assign)({},t);delete c.a;var o=c;return a+JSON.stringify(o)+JSON.stringify(c)}console.log(f({a:1,b:2}));"),
        ),
    ];
    for (label, text) in &programs {
        let code = transformed(true, text);
        assert!(!code.contains("...o }"), "{label}: {code}");
    }
    runs_like_node(&programs);
}

#[test]
fn a_rest_after_picks_becomes_a_rest_element() {
    let text = program(
        "function f(s){var t=s,a=t.a,u=t.b,b=u===void 0?5:u,c=(0,$jscomp.assign)({},t);delete c.a;delete c.b;var o=c;return a+b+JSON.stringify(o)}console.log(f({a:1,c:3}),f({a:1,b:2,d:4}));",
    );
    let code = transformed(true, &text);
    assert!(code.contains("{ a, b = 5, ...o } = s"), "{code}");
    runs_like_node(&[("rest", text)]);
}

#[test]
fn an_object_spread_keeps_the_assign_helpers_key_order_in_v8() {
    let repeated = program(
        "function f(s){return(0,$jscomp.assign)({},s,{a:1,d:1},{a:2})}console.log(Reflect.ownKeys(f({b:1})).join());",
    );
    let code = transformed(true, &repeated);
    assert!(
        code.contains("...s,\n    [\"a\"]: 1,\n    d: 1,\n    a: 2\n"),
        "{code}"
    );
    let single = program(
        "function f(s){return(0,$jscomp.assign)({},s,{a:1,d:1})}console.log(Reflect.ownKeys(f({b:1})).join());",
    );
    assert!(!transformed(true, &single).contains("[\"a\"]"));
    runs_like_node(&[("repeated", repeated), ("single", single)]);
}
