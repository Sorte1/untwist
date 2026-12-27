use std::path::Path;

use untwist_core::pass::{PassCtor, PassOptions};
use untwist_testing::node::printed_by_node;
use untwist_testing::{transform_report, Allocator};
use untwist_unminify::{transpile_ctors, unminify_ctors, untranspile_ctors};

const LEFT: &str = "(this && this.__";

const FIXTURES: [(&str, &str); 10] = [
    ("__assign", "spread.es5.js"),
    ("__spreadArray", "spread.es5.js"),
    ("__spreadArray", "spread.es5-iter.js"),
    ("__read", "spread.es5-iter.js"),
    ("__rest", "rest.es5.js"),
    ("__extends", "classes.es5.js"),
    ("__generator", "generators.es5.js"),
    ("__values", "destructure.es5-iter.js"),
    ("__awaiter", "async.es5.js"),
    ("__awaiter", "async.es2015.js"),
];

const USES: [(&str, &str, &str); 3] = [
    (
        "__assign",
        "spread.es5.js",
        "function make(S) { return JSON.stringify(__assign(__assign({}, S), { a: 1 })); }\nconsole.log(make({ b: 1 }));\n",
    ),
    (
        "__spreadArray",
        "spread.es5.js",
        "function make(S) { return __spreadArray([S], [2], false).length; }\nconsole.log(make(1));\n",
    ),
    (
        "__read",
        "spread.es5-iter.js",
        "function make(S) { var _a = __read([S, 2], 2), x = _a[0], y = _a[1]; return x + y; }\nconsole.log(make(1));\n",
    ),
];

fn ctors<'a>() -> Vec<PassCtor<'a>> {
    let mut ctors = transpile_ctors();
    ctors.extend(unminify_ctors());
    ctors.extend(untranspile_ctors());
    ctors
}

fn run(source: &str, unsafe_transforms: bool) -> String {
    let alloc = Allocator::default();
    let options = PassOptions {
        unsafe_transforms,
        extended: true,
        ..PassOptions::default()
    };
    transform_report(&alloc, source, &ctors(), options).0
}

fn definition(name: &str, fixture: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/untranspile/ts")
        .join(fixture);
    let text = std::fs::read_to_string(&path).unwrap();
    let start = text.find(&format!("var {name} = ")).unwrap();
    let rest = &text[start..];
    let end = ["\n};\n", "\n})();\n"]
        .iter()
        .filter_map(|close| rest.find(close).map(|at| at + close.len()))
        .min()
        .unwrap();
    rest[..end].to_string()
}

fn respelled(definition: &str) -> [String; 5] {
    let name_end = |text: &str| text.find(") || ").unwrap() + ") || ".len();
    let start = definition.find(LEFT).unwrap();
    let function = &definition[start + name_end(&definition[start..])..];
    let head = &definition[..start];
    [
        definition
            .replacen("this && this.", "undefined && undefined.", 1)
            .to_string(),
        definition.replacen("this && this.", "void 0 && (void 0).", 1),
        format!("{head}{function}"),
        format!(
            "{head}(0, {});\n",
            function.trim_end().trim_end_matches(';')
        ),
        format!(
            "var other = 1;\n{head}undefined && undefined.{}",
            definition[start + LEFT.len() - 2..].replacen(") ||", " ||", 1)
        ),
    ]
}

fn assert_node_agrees(source: &str, code: &str) {
    if let Some(expected) = printed_by_node(source) {
        assert_eq!(printed_by_node(code), Some(expected), "{source}\n{code}");
    }
}

#[test]
fn every_typescript_helper_is_known_without_its_this_test() {
    for (name, fixture) in FIXTURES {
        for source in respelled(&definition(name, fixture)) {
            let code = run(&format!("(function () {{\n{source}}})();\n"), true);
            assert!(!code.contains(name), "{source}\n{code}");
        }
    }
}

#[test]
fn calls_of_an_undefined_form_become_syntax() {
    for (name, fixture, user) in USES {
        for helper in respelled(&definition(name, fixture)) {
            let source = format!("{helper}{user}");
            let code = run(&source, true);
            assert!(!code.contains(&format!("{name}(")), "{source}\n{code}");
            assert_node_agrees(&source, &code);
        }
    }
}

#[test]
fn a_literal_source_of_an_undefined_form_converts_in_the_default_lane() {
    let (name, fixture, user) = USES[1];
    for helper in respelled(&definition(name, fixture)) {
        let source = format!("{helper}{user}");
        let code = run(&format!("{source}export {{}};\n"), false);
        assert!(!code.contains("__spreadArray(["), "{source}\n{code}");
        assert_node_agrees(&source, &code.replace("export {};", ""));
    }
}

#[test]
fn a_left_side_that_is_not_the_constant_undefined_keeps_the_helper() {
    let (name, fixture, user) = USES[0];
    let helper = definition(name, fixture);
    let other = "{ __assign: function () { return { other: 1 }; } }";
    let form = |left: &str| helper.replacen("this && this.__assign", left, 1);
    let undefined = "undefined && undefined.__assign";
    for source in [
        format!(
            "(function (undefined) {{\n{}{user}}})({other});\n",
            form(undefined)
        ),
        format!(
            "(function () {{\nvar undefined = {other};\n{}{user}}})();\n",
            form(undefined)
        ),
        format!(
            "var held = {other};\n{}{user}",
            form("held && held.__assign")
        ),
        format!("{}{user}", form("undefined || undefined.__assign"))
            .replace("console.log(make({ b: 1 }));", ""),
        format!("{}{user}", form("undefined && undefined.__other")),
        format!("{}{user}", form("void console.log(1) && (void 0).__assign")),
        format!(
            "var held = {other};\n{}{user}",
            form("undefined && undefined.__assign || held.__assign")
        ),
    ] {
        for unsafe_transforms in [false, true] {
            let code = run(&source, unsafe_transforms);
            assert!(code.contains("__assign("), "{source}\n{code}");
            assert_node_agrees(&source, &code);
        }
    }
}

#[test]
fn a_changed_body_keeps_an_undefined_form() {
    let (name, fixture, user) = USES[0];
    for helper in respelled(&definition(name, fixture)) {
        let source = format!("{}{user}", helper.replacen("i = 1", "i = 2", 1));
        let code = run(&source, true);
        assert!(code.contains("__assign("), "{source}\n{code}");
        assert_node_agrees(&source, &code);
    }
}

#[test]
fn babel_6_sliced_to_array_in_a_called_function_becomes_destructuring_only_under_unsafe() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/untranspile/matrix/babel6-6/ie11/for-of.js");
    let source = std::fs::read_to_string(path).unwrap();
    for (unsafe_transforms, kept) in [(false, true), (true, false)] {
        let code = run(&source, unsafe_transforms);
        assert_eq!(code.contains("_slicedToArray("), kept, "{code}");
        assert_node_agrees(&source, &code);
    }
}
