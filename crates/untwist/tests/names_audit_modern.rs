use std::path::{Path, PathBuf};

use untwist::{parse_modern_baseline, Options, Pipeline, PANICKED, UNPACK_PANICKED};
use untwist_rename::library::audit::audit_names_for_tests;

const CORE_JS_INPUTS: [&str; 9] = [
    "bundle-matrix/corejs/esbuild0.28-cjs/index.js",
    "bundle-matrix/corejs/esbuild0.28-iife/index.js",
    "bundle-matrix/corejs/rollup4-cjs29-umd/index.js",
    "bundle-matrix/corejs/rollup4-cjs29-system/index.js",
    "bundle-matrix/corejs/vite7-iife/index.js",
    "libraries/core-js/babel-entry.rollup-cjs.js",
    "libraries/core-js/babel-usage.rollup-cjs.esbuild.js",
    "libraries/core-js/rollup-cjs.swc.js",
    "modern/babel-usage.core-js-3.39.0.rollup-cjs.terser.js",
];

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

fn options(unsafe_transforms: bool) -> Options {
    Options {
        unsafe_transforms,
        modern: Some(parse_modern_baseline("es2020").expect("a baseline")),
        ..Options::default()
    }
}

fn notes(source: &str, unsafe_transforms: bool) -> Vec<String> {
    Pipeline::new(options(unsafe_transforms))
        .run(source)
        .notes
        .iter()
        .map(|note| note.message.clone())
        .collect()
}

fn failing(misses: impl Fn(&[String]) -> bool) -> String {
    audit_names_for_tests(true);
    CORE_JS_INPUTS
        .iter()
        .flat_map(|name| [(name, false), (name, true)])
        .filter(|(name, unsafe_transforms)| {
            let source = std::fs::read_to_string(fixture(name)).expect("a fixture");
            misses(&notes(&source, *unsafe_transforms))
        })
        .map(|(name, unsafe_transforms)| format!("{name} (unsafe {unsafe_transforms})\n"))
        .collect()
}

#[test]
fn modern_never_reuses_a_library_match_from_before_its_own_edits() {
    let stale = failing(|notes| {
        notes
            .iter()
            .any(|note| [PANICKED, UNPACK_PANICKED].contains(&note.as_str()))
    });
    assert!(stale.is_empty(), "{stale}");
}

#[test]
fn modern_does_not_deny_the_core_js_modules_it_removed() {
    let denied = failing(|notes| {
        notes
            .iter()
            .any(|note| note.contains("no core-js module was recognised"))
    });
    assert!(denied.is_empty(), "{denied}");
}
