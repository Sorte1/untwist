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

const CLOSURES: &str = "simple-es5--for-of-closures-1.js";
const BLOCKS: &str = "simple-es5--block-scoping-1.js";
const EXITS: &str = "simple-es5--for-of-exits-1.js";
const LOOP: &str = "$jscomp$loop";

#[test]
fn loop_objects_become_per_iteration_bindings_under_unsafe() {
    for name in [CLOSURES, BLOCKS, EXITS] {
        let code = transformed(true, &fixture(name));
        assert!(!code.contains(LOOP), "{name}: {code}");
        assert!(!code.contains("$jscomp."), "{name}: {code}");
    }
}

#[test]
fn a_counted_loop_keeps_its_let_head() {
    let code = transformed(true, &fixture(BLOCKS));
    assert!(
        code.contains("for (let i$jscomp$7 = 0; i$jscomp$7 < 3; i$jscomp$7++)"),
        "{code}"
    );
    assert!(code.contains("var fns = [];\nfor (let"), "{code}");
}

#[test]
fn an_iterator_that_replaces_a_parameter_becomes_a_for_of_loop() {
    let code = transformed(true, &fixture(BLOCKS));
    assert!(code.contains("for (let item$jscomp$21 of a)"), "{code}");
}

#[test]
fn closures_over_for_of_values_become_for_of_loops_under_unsafe() {
    let code = transformed(true, &fixture(CLOSURES));
    assert!(!code.contains("makeIterator"), "{code}");
    assert!(code.contains("for (let word of \"abc\")"), "{code}");
    assert!(
        code.contains("let [key$jscomp$57, value$jscomp$205] ="),
        "{code}"
    );
}

#[test]
fn a_loop_object_read_as_a_whole_is_kept() {
    let text = tampered(
        BLOCKS,
        "fns.push(function(a){return function(){return a.i$jscomp$7}}($jscomp$loop$m840115322$50))",
        "fns.push(function(a){return function(){return a.i$jscomp$7}}($jscomp$loop$m840115322$50)),fns.push($jscomp$loop$m840115322$50)",
    );
    let code = transformed(true, &text);
    assert!(code.contains(".i$jscomp$7"), "{code}");
}

#[test]
fn a_closure_reading_the_loop_object_directly_is_kept() {
    let text = tampered(
        BLOCKS,
        "fns.push(function(a){return function(){return a.i$jscomp$7}}($jscomp$loop$m840115322$50))",
        "fns.push(function(){return $jscomp$loop$m840115322$50.i$jscomp$7})",
    );
    let code = transformed(true, &text);
    assert!(code.contains(".i$jscomp$7"), "{code}");
}

#[test]
fn restored_loops_still_run_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs: Vec<(String, String)> = [CLOSURES, BLOCKS, EXITS]
        .iter()
        .map(|name| (name.to_string(), fixture(name)))
        .collect();
    let run_safe = |text: &str| transformed(false, text);
    let run_unsafe = |text: &str| transformed(true, text);
    let modes: [Mode<'_>; 2] = [("default", &run_safe), ("unsafe", &run_unsafe)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
