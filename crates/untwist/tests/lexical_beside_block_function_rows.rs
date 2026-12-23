use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, script_mismatches, Mode};

const WRITTEN: [(&str, &str); 7] = [
    (
        "plain-write.js",
        "(() => { let k = 1; { function k() {} } k = globalThis.zz || 2; console.log(k); })();",
    ),
    (
        "write-in-a-block-function.js",
        "(() => { let k = 1; { function k() {} } { function set() { k = 2; } set(); } console.log(k); })();",
    ),
    (
        "write-in-a-function-nested-in-the-block-function.js",
        "(() => { let k = 1; { function j() { (() => { k += 1; })(); } j(); } { function k() {} } console.log(k); })();",
    ),
    (
        "update-in-a-loop.js",
        "(() => { let k = 1; { function k() {} } for (; k < 3; k++) console.log(k); console.log(k); })();",
    ),
    (
        "write-by-destructuring.js",
        "(() => { let k = 1; { function k() {} } [k] = [2]; console.log(k); })();",
    ),
    (
        "write-in-a-direct-eval.js",
        "(() => { let k = 1; { function k() {} } eval(\"k = 2\"); console.log(k); })();",
    ),
    (
        "write-in-an-eval-of-a-block-function.js",
        "(() => { let k = 1; { function k() {} } { function run(code) { eval(code); } run(\"k = 2\"); } console.log(k); })();",
    ),
];

const UNWRITTEN: [(&str, &str); 3] = [
    (
        "let.js",
        "(() => { let k = Date.now(); { function k() {} } console.log(typeof k, k === k); })();",
    ),
    (
        "write-to-the-block-function.js",
        "(() => { let k = Date.now(); { function k() {} k = 2; console.log(k); } console.log(typeof k, k === k); })();",
    ),
    (
        "write-to-a-shadowing-name.js",
        "(() => { let k = Date.now(); { function k() {} } ((k) => { k = 3; console.log(k); })(1); console.log(typeof k, k === k); })();",
    ),
];

const ARROWS: [(&str, &str); 3] = [
    (
        "const-function.js",
        "(() => { const r = Date.now(); const g = function () { return 2; }; if (r) { function g() { return null; } } console.log(g()); })();",
    ),
    (
        "let-function.js",
        "(() => { const r = Date.now(); let g = function () { return 2; }; if (r) { function g() { return null; } } console.log(g()); })();",
    ),
    (
        "class-field.js",
        "(() => { const r = Date.now(); class g { static h = function () { return 2; }; } if (r) { function g() { return null; } } console.log(g.h(), typeof g); })();",
    ),
];

const REPLACED: [(&str, &str); 4] = [
    (
        "var-function.js",
        "(() => { const r = Date.now(); var g = function () { return 2; }; console.log(g()); if (r) { function g() { return null; } } console.log(g()); })();",
    ),
    (
        "var-in-a-switch.js",
        "(() => { const r = Date.now(); var g = function () { return 2; }; switch (typeof r) { case \"number\": function g() { return null; } } console.log(g()); })();",
    ),
    (
        "parameter-and-var.js",
        "((g) => { var g = function () { return 2; }; if (Date.now()) { function g() { return null; } } console.log(g()); })(1);",
    ),
    (
        "assigned-let.js",
        "(() => { const r = Date.now(); let g = function () { return 2; }; if (r) { function g() { return null; } } if (r) g = function () { return 3; }; console.log(g()); })();",
    ),
];

const SHARED: [&str; 3] = [
    "k = 2;",
    "{ function set() { k = 2; } set(); }",
    "eval(\"k = 2\");",
];

fn options(unsafe_transforms: bool) -> Options {
    Options {
        unsafe_transforms,
        unpack: false,
        ..Options::default()
    }
}

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(options(unsafe_transforms))
        .run(source)
        .code()
        .to_string()
}

fn like_node(rows: &[(&str, &str)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs: Vec<(String, String)> = rows
        .iter()
        .map(|(label, source)| (label.to_string(), source.to_string()))
        .collect();
    let default = |source: &str| lane(source, false);
    let unsafe_lane = |source: &str| lane(source, true);
    let runs: [Mode<'_>; 2] = [("default", &default), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, &programs, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_written_let_beside_a_block_function_never_becomes_const() {
    for (label, source) in WRITTEN {
        for unsafe_transforms in [false, true] {
            let code = lane(source, unsafe_transforms);
            assert!(!code.contains("const k"), "{label}\n{code}");
        }
    }
    like_node(&WRITTEN);
}

#[test]
fn an_unwritten_let_beside_a_block_function_becomes_const() {
    for (label, source) in UNWRITTEN {
        for unsafe_transforms in [false, true] {
            let code = lane(source, unsafe_transforms);
            assert!(code.contains("const k"), "{label}\n{code}");
        }
    }
    like_node(&UNWRITTEN);
}

#[test]
fn a_function_in_a_lexical_binding_beside_a_block_function_becomes_an_arrow() {
    for (label, source) in &ARROWS[..2] {
        for unsafe_transforms in [false, true] {
            let code = lane(source, unsafe_transforms);
            assert!(!code.contains("g = function"), "{label}\n{code}");
        }
    }
    like_node(&ARROWS);
}

#[test]
fn a_function_in_a_binding_that_changes_never_becomes_const() {
    for (label, source) in REPLACED {
        for unsafe_transforms in [false, true] {
            let code = lane(source, unsafe_transforms);
            assert!(!code.contains("const g"), "{label}\n{code}");
        }
    }
    like_node(&REPLACED);
}

#[test]
fn a_let_that_another_script_writes_never_becomes_const() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let first = "let k = 1; { function k() {} } function show() { console.log(k); } show();";
    let rows: Vec<Vec<String>> = SHARED
        .iter()
        .map(|write| vec![first.to_string(), write.to_string(), "show();".to_string()])
        .collect();
    for unsafe_transforms in [false, true] {
        let run = |scripts: &[String]| {
            let sources: Vec<&str> = scripts.iter().map(String::as_str).collect();
            let codes = Pipeline::new(options(unsafe_transforms))
                .run_many(&sources)
                .codes;
            assert!(!codes[0].contains("const k"), "{}", codes[0]);
            codes
        };
        let wrong = script_mismatches(&node, &rows, &run);
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
