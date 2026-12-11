use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

fn data(name: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/closure_async_delegation")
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

#[test]
fn simple_delegation_becomes_yield_star_under_unsafe() {
    let code = transformed(true, &data("simple.js"));
    assert!(
        code.contains("async function* early() {\n  yield* inner(\"b\");"),
        "{code}"
    );
    assert!(code.contains("return a + \":done\";"), "{code}");
}

#[test]
fn a_yielded_delegation_result_keeps_its_wrapper() {
    let code = transformed(true, &data("simple.js"));
    assert!(code.contains("YIELD_STAR, inner(\"a\")"), "{code}");
}

#[test]
fn advanced_delegation_becomes_yield_star_under_unsafe() {
    let code = transformed(true, &data("advanced.js"));
    assert!(code.contains("{\n  yield* qa(\"b\");"), "{code}");
}

#[test]
fn the_default_lane_keeps_the_wrapper() {
    let code = transformed(false, &data("simple.js"));
    assert!(code.contains("YIELD_STAR"), "{code}");
}

#[test]
fn delegating_async_generators_run_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs: Vec<(String, String)> = ["simple.js", "advanced.js"]
        .into_iter()
        .map(|name| (name.to_string(), data(name)))
        .collect();
    let run_unsafe = |text: &str| transformed(true, text);
    let run_default = |text: &str| transformed(false, text);
    let modes: [Mode<'_>; 2] = [("unsafe", &run_unsafe), ("default", &run_default)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
