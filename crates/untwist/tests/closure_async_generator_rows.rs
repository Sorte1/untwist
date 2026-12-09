use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const AGEN: &str = "simple-es5--async-generators-1.js";
const WRAPPER: &str = "AsyncGeneratorWrapper";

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

fn tampered(from: &str, to: &str) -> String {
    let text = fixture(AGEN);
    assert!(text.contains(from), "{AGEN} does not hold {from}");
    text.replacen(from, to, 1)
}

#[test]
fn closure_async_generators_become_async_generator_functions_under_unsafe() {
    let code = transformed(true, &fixture(AGEN));
    assert!(code.contains("async function* ticker(a)"), "{code}");
    assert!(code.contains("await null;\n    yield d * 10;"), "{code}");
    assert!(code.contains("async function* relay(a)"), "{code}");
    assert!(!code.contains("$jscomp"), "{code}");
}

#[test]
fn for_await_loops_come_back_from_their_nested_finally_blocks() {
    let code = transformed(true, &fixture(AGEN));
    assert!(
        code.contains("for await (g of a) {\n    yield g + 1;"),
        "{code}"
    );
    assert!(code.contains("for await (h of relay(ticker(3)))"), "{code}");
    assert!(!code.contains("makeAsyncIterator"), "{code}");
}

#[test]
fn the_default_lane_keeps_closure_async_generators() {
    let code = transformed(false, &fixture(AGEN));
    assert!(code.contains(WRAPPER), "{code}");
    assert!(!code.contains("async function*"), "{code}");
}

#[test]
fn a_wrapped_generator_with_a_parameter_keeps_its_wrapper() {
    let text = tampered("function c(){var d;return", "function c(z){var d;return");
    let code = transformed(true, &text);
    assert!(code.contains(WRAPPER), "{code}");
}

#[test]
fn an_iterator_read_inside_the_loop_keeps_the_for_await_machinery() {
    let text = tampered("g=e.value;return l.yield", "g=e.value,f;return l.yield");
    let code = transformed(true, &text);
    assert!(code.contains("makeAsyncIterator"), "{code}");
}

#[test]
fn a_nested_finally_at_the_wrong_depth_keeps_the_state_machine() {
    let text = tampered(
        "enterFinallyBlock(0,0,1);if(d)throw d.error;l.leaveFinallyBlock(11,1)",
        "enterFinallyBlock(0,0,0);if(d)throw d.error;l.leaveFinallyBlock(11,0)",
    );
    let code = transformed(true, &text);
    assert!(code.contains("enterFinallyBlock(0, 0, 0)"), "{code}");
}

#[test]
fn restored_async_generators_still_run_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs: Vec<(String, String)> = vec![
        (AGEN.to_string(), fixture(AGEN)),
        (
            "parameter".to_string(),
            tampered("function c(){var d;return", "function c(z){var d;return"),
        ),
        (
            "iterator-read".to_string(),
            tampered("g=e.value;return l.yield", "g=e.value,f;return l.yield"),
        ),
    ];
    let run_safe = |text: &str| transformed(false, text);
    let run_unsafe = |text: &str| transformed(true, text);
    let modes: [Mode<'_>; 2] = [("default", &run_safe), ("unsafe", &run_unsafe)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
