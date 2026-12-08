use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{node_or_skip, printed};

const WEBPACK_BUNDLES: [&str; 4] = [
    "webpack-prod-default",
    "webpack-dev-strings",
    "webpack-prod-heavy",
    "webpack-prod-self-defending",
];

const SELF_DEFENDING_CALL: &str = "a0_0x495380=a0_0x5963af(this,";

const UNPROVEN_DISPATCHES: [(&str, &str, &str); 2] = [
    (
        "module table written",
        "_0x41cc1a={};function _0x58fa17",
        "_0x41cc1a={};_0x504f21[0x1]=function(){};function _0x58fa17",
    ),
    (
        "require handed out",
        "_0x1383bd(0x365)[",
        "globalThis.r=_0x1383bd,_0x1383bd(0x365)[",
    ),
];

const CACHED_RECORD: &str = "return _0x10dc6b[_0x4a278a(0xf2)];";

const ESCAPING_RECORDS: [(&str, &str, &str); 3] = [
    ("record returned", CACHED_RECORD, "return _0x10dc6b;"),
    (
        "record field called",
        CACHED_RECORD,
        "return _0x10dc6b[_0x4a278a(0xf2)]();",
    ),
    (
        "record binding reassigned",
        "_0x10dc6b=_0xb58bb[_0x1383bd];",
        "_0x10dc6b=_0xb58bb[_0x1383bd];_0x10dc6b=_0x10dc6b||_0x10dc6b;",
    ),
];

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/decoded_keys")
}

fn read(name: &str) -> String {
    std::fs::read_to_string(data().join(name)).unwrap()
}

fn default_lane(source: &str) -> String {
    Pipeline::new(Options::default())
        .run(source)
        .code()
        .to_string()
}

fn prints_the_same(expected_from: &str, output: &str) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let expected = printed(&node, dir.path(), expected_from);
    let actual = printed(&node, dir.path(), output);
    assert!(
        expected.is_ok() && expected == actual,
        "{expected:?} vs {actual:?}\n{output}"
    );
}

fn array_function(source: &str) -> &str {
    let at = source.find("(){").expect("an array function");
    let start = source[..at].rfind("function ").expect("a declaration") + "function ".len();
    &source[start..at]
}

#[test]
fn obfuscated_webpack_bundles_lose_their_machinery_in_the_default_lane() {
    for label in WEBPACK_BUNDLES {
        let source = read(&format!("{label}.js"));
        let output = default_lane(&source);
        assert!(
            !output.contains(array_function(&source)),
            "{label} keeps its string array:\n{output}"
        );
        assert!(output.contains("\"hello, \""), "{label}:\n{output}");
    }
}

#[test]
fn obfuscated_webpack_bundles_print_like_node_in_the_default_lane() {
    for label in WEBPACK_BUNDLES {
        let source = read(&format!("{label}.js"));
        prints_the_same(&source, &default_lane(&source));
    }
}

#[test]
fn a_require_specifier_behind_function_wrappers_is_decoded_in_the_default_lane() {
    let source = read("require-wrapped.js");
    let output = default_lane(&source);
    assert!(output.contains("require(\"node:path\")"), "{output}");
    assert!(!output.contains(array_function(&source)), "{output}");
    prints_the_same(&read("require-wrapped.source.js"), &output);
}

#[test]
fn a_key_that_decodes_to_the_array_function_name_keeps_the_machinery() {
    let source = read("reads-array-by-decoded-key.js");
    let output = default_lane(&source);
    assert!(output.contains("function _0xbeef("), "{output}");
    prints_the_same(&source, &output);
}

#[test]
fn a_cached_module_record_that_escapes_its_binding_keeps_the_machinery() {
    let source = read("webpack-prod-default.js");
    let array = array_function(&source);
    for (label, from, to) in ESCAPING_RECORDS {
        assert_eq!(source.matches(from).count(), 1, "{label}");
        let variant = source.replace(from, to);
        let output = default_lane(&variant);
        assert!(
            output.contains(array),
            "{label} drops the machinery:\n{output}"
        );
        prints_the_same(&variant, &output);
    }
}

#[test]
fn a_self_defending_block_beside_a_proven_webpack_bootstrap_is_removed_in_the_default_lane() {
    let source = read("webpack-prod-self-defending.js");
    assert_eq!(source.matches(SELF_DEFENDING_CALL).count(), 1);
    let output = default_lane(&source);
    assert!(!output.contains("a0_0x5963af(this"), "{output}");
}

#[test]
fn a_self_defending_block_beside_an_unproven_webpack_bootstrap_stays() {
    let source = read("webpack-prod-self-defending.js");
    for (label, from, to) in UNPROVEN_DISPATCHES {
        assert_eq!(source.matches(from).count(), 1, "{label}");
        let variant = source.replace(from, to);
        let output = default_lane(&variant);
        assert!(
            output.contains("a0_0x5963af(this"),
            "{label} drops the block:\n{output}"
        );
        prints_the_same(&variant, &output);
    }
}

#[test]
fn a_heavy_bundle_whose_require_escapes_keeps_the_machinery() {
    let source = read("webpack-prod-heavy.js");
    let from = "_0x3f15c5[_0x4138cb(0x1a9,'pi2^')+'o'](_0x236eee,";
    assert_eq!(source.matches(from).count(), 1);
    let variant = source.replace(from, &format!("globalThis.r=_0x236eee,{from}"));
    let output = default_lane(&variant);
    assert!(output.contains(array_function(&source)), "{output}");
    prints_the_same(&variant, &output);
}
