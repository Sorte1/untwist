use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

fn fixture(name: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/closure")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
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

fn tampered(name: &str, from: &str, to: &str) -> String {
    let text = fixture(name);
    assert!(text.contains(from), "{name} does not hold {from}");
    text.replacen(from, to, 1)
}

const PARAMS: &str = "simple-es5--params-1.js";
const TEMPLATES: &str = "simple-es5--template-literals-1.js";
const MAKE: &str = "$jscomp.makeIterator)";

#[test]
fn closure_array_destructuring_becomes_a_pattern_under_unsafe() {
    let code = transformed(true, &fixture("simple-es5--class-early-return-1.js"));
    assert!(
        code.contains("[first, second] = [new Pooled(\"a\"), new Pooled(\"b\", 16)]"),
        "{code}"
    );
    let fib = transformed(true, &fixture("simple-es5--generators-1.js"));
    assert!(fib.contains("[b, c] = [0, 1]"), "{fib}");
    assert!(!fib.contains(MAKE), "{fib}");
}

#[test]
fn holes_defaults_and_rest_keep_their_places_in_the_pattern() {
    let code = transformed(true, &fixture("simple-es5--destructuring-1.js"));
    assert!(
        code.contains("[a, , b = 10, ...rest] = [1, 2, undefined, 4, 5]"),
        "{code}"
    );
    assert!(code.contains("[m, n] = [n, m]"), "{code}");
}

#[test]
fn parameter_and_nested_destructuring_need_no_iterator_helper() {
    let code = transformed(true, &fixture("simple-es5--destructuring-1.js"));
    assert!(!code.contains(MAKE), "{code}");
    assert!(code.contains("function swap([c, d])"), "{code}");
    assert!(
        code.contains("var { list: [{ id, tags: [, second] }] } = data;"),
        "{code}"
    );
    assert!(
        code.contains("var { x, y: why = 2, z: { deep } = { deep: \"d\" }"),
        "{code}"
    );
}

#[test]
fn rest_arguments_become_rest_parameters_in_both_lanes() {
    for lane in [false, true] {
        let code = transformed(lane, &fixture(PARAMS));
        assert!(code.contains("function collect(a, ...b)"), "{code}");
        assert!(!code.contains("getRestArguments.apply"), "{code}");
    }
}

#[test]
fn a_function_that_reads_arguments_again_keeps_its_rest_helper() {
    let text = tampered(
        PARAMS,
        "return a+\":\"+b.join(\",\")",
        "return arguments.length+a+\":\"+b.join(\",\")",
    );
    let code = transformed(true, &text);
    assert!(!code.contains("function collect(a, ...b)"), "{code}");
}

#[test]
fn template_objects_become_tagged_templates_under_unsafe() {
    let code = transformed(true, &fixture(TEMPLATES));
    assert!(code.contains("tag`a${1}b${2}c`"), "{code}");
    assert!(!code.contains("createTemplateTagFirstArg("), "{code}");
}

#[test]
fn a_raw_string_that_does_not_cook_to_its_value_keeps_the_template_object() {
    let text = tampered(TEMPLATES, "[\"\\\\n\",\"\\\\t\"]", "[\"\\\\n\",\"\\\\q\"]");
    let code = transformed(true, &text);
    assert!(code.contains("createTemplateTagFirstArgWithRaw("), "{code}");
}

#[test]
fn restored_helpers_still_run_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs: Vec<(String, String)> = [
        "simple-es5--class-early-return-1.js",
        "simple-es5--destructuring-1.js",
        "simple-es5--for-of-1.js",
        "simple-es5--generators-1.js",
        PARAMS,
        TEMPLATES,
    ]
    .iter()
    .map(|name| (name.to_string(), fixture(name)))
    .collect();
    let run_safe = |text: &str| transformed(false, text);
    let run_unsafe = |text: &str| transformed(true, text);
    let modes: [Mode<'_>; 2] = [("default", &run_safe), ("unsafe", &run_unsafe)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
