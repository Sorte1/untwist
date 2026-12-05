use std::path::{Path, PathBuf};

use untwist::{Options, Output, Pipeline};
use untwist_deobfuscate::notes;
use untwist_testing::node_rows::{node_or_skip, printed};

const DECODER: &str = "_0x38f4(";

const BUNDLER_PRELUDES: [(&str, &str); 4] = [
    (
        "esbuild define helpers",
        "var __defProp = Object.defineProperty;\nvar __defNormalProp = (obj, key, value) => key in obj ? __defProp(obj, key, { enumerable: true, configurable: true, writable: true, value }) : obj[key] = value;\nvar __publicField = (obj, key, value) => __defNormalProp(obj, typeof key !== \"symbol\" ? key + \"\" : key, value);\nvar _a;\n",
    ),
    (
        "esbuild interop helpers",
        "var __create = Object.create;\nvar __getOwnPropNames = Object.getOwnPropertyNames;\nvar __getProtoOf = Object.getPrototypeOf, __hasOwnProp = Object.prototype.hasOwnProperty;\n",
    ),
    ("a math alias", "var __pow = Math.pow;\n"),
    ("a symbol read", "var iterator = Symbol.iterator;\n"),
];

const ACTIVE_PRELUDES: [(&str, &str); 6] = [
    (
        "a getter on a local object",
        "var o = { get d() { return 1; } };\nvar d = o.d;\n",
    ),
    ("a member of a host global", "var d = globalThis.process;\n"),
    (
        "a computed member",
        "var k = \"defineProperty\";\nvar d = Object[k];\n",
    ),
    (
        "a built-in call",
        "var d = Object.defineProperty({}, \"x\", { value: 1 });\n",
    ),
    (
        "a shadowed built-in",
        "function Object() {}\nvar d = Object.defineProperty;\n",
    ),
    ("a function's caller", "var d = Object.caller;\n"),
];

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn body() -> String {
    read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/bundler_prelude/body.js"))
}

fn vite_bundle() -> String {
    read(&root().join("fixtures/obfuscator-plugins/vite-strings--classes-1.js"))
}

fn run(source: &str, unsafe_lane: bool) -> Output {
    Pipeline::new(Options {
        unsafe_transforms: unsafe_lane,
        ..Options::default()
    })
    .run(source)
}

fn refused_before_rotator(out: &Output) -> bool {
    out.notes
        .iter()
        .any(|note| note.message.contains(notes::CODE_BEFORE_ROTATOR))
}

fn prints_the_same(input: &str, output: &str) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let expected = printed(&node, dir.path(), input);
    let actual = printed(&node, dir.path(), output);
    assert!(
        expected.is_ok() && expected == actual,
        "{expected:?} vs {actual:?}\n{output}"
    );
}

fn array_functions(source: &str) -> Vec<&str> {
    source
        .match_indices("function _0x")
        .map(|(at, _)| &source[at + "function ".len()..])
        .filter_map(|rest| {
            let end = rest.find('(')?;
            rest[end..].starts_with("()").then_some(&rest[..end])
        })
        .collect()
}

#[test]
fn a_vite_class_bundle_loses_both_string_arrays_under_unsafe() {
    let source = vite_bundle();
    let out = run(&source, true);
    let code = out.code();
    assert!(!refused_before_rotator(&out), "{:#?}", out.notes);
    let arrays = array_functions(&source);
    assert_eq!(arrays.len(), 2, "{arrays:?}");
    for array in arrays {
        assert!(!code.contains(array), "{array}:\n{code}");
    }
    assert!(code.contains("__publicField"), "{code}");
    prints_the_same(&source, code);
}

#[test]
fn a_vite_class_bundle_prints_like_node_in_both_lanes() {
    let source = vite_bundle();
    for unsafe_lane in [false, true] {
        prints_the_same(&source, run(&source, unsafe_lane).code());
    }
}

#[test]
fn bundler_helper_preludes_do_not_block_the_rotator_under_unsafe() {
    for (label, prelude) in BUNDLER_PRELUDES {
        let source = format!("{prelude}{}", body());
        let out = run(&source, true);
        let code = out.code();
        assert!(!refused_before_rotator(&out), "{label}: {:#?}", out.notes);
        assert!(!code.contains(DECODER), "{label}:\n{code}");
        assert!(code.contains("\"hello\""), "{label}:\n{code}");
        prints_the_same(&source, code);
    }
}

#[test]
fn an_arrow_function_prelude_does_not_block_the_rotator_in_either_lane() {
    let source = format!("var add = (a, b) => a + b;\n{}", body());
    for unsafe_lane in [false, true] {
        let out = run(&source, unsafe_lane);
        let code = out.code();
        assert!(
            !refused_before_rotator(&out),
            "{unsafe_lane}: {:#?}",
            out.notes
        );
        assert!(!code.contains(DECODER), "{unsafe_lane}:\n{code}");
        prints_the_same(&source, code);
    }
}

#[test]
fn a_built_in_member_read_before_the_rotator_stays_refused_in_the_default_lane() {
    let source = format!("var __defProp = Object.defineProperty;\n{}", body());
    let out = run(&source, false);
    assert!(out.code().contains(DECODER), "{}", out.code());
    prints_the_same(&source, out.code());
}

#[test]
fn preludes_that_may_run_code_stay_refused_under_unsafe() {
    for (label, prelude) in ACTIVE_PRELUDES {
        let source = format!("{prelude}{}", body());
        let out = run(&source, true);
        assert!(refused_before_rotator(&out), "{label}: {:#?}", out.notes);
        prints_the_same(&source, out.code());
    }
}
