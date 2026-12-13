use std::path::{Path, PathBuf};

use untwist_wasm::report::{run_report_with_wasm, RunReport, WasmFiles};

const EXTRAS: &str = "refusals strings links";
const WITH_KEYS: &str = "refusals strings links libraries";

const INPUTS: [&str; 5] = [
    "library-collection/inputs/eventemitter3.rollup-cjs.terser.js",
    "libraries/tslib/rollup-cjs.terser.obf.js",
    "libraries/babel-helpers/inline.rollup-cjs.terser.obf.js",
    "libraries/regenerator-runtime/webpack5.prod.js",
    "libraries/babel-helpers/inline.webpack5.prod.obf.js",
];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn read(path: &str) -> Vec<u8> {
    std::fs::read(fixtures().join(path)).expect("a fixture file")
}

fn attach() {
    let index = String::from_utf8(read("library-collection/collection.json")).expect("utf-8");
    let json: serde_json::Value = serde_json::from_str(&index).expect("json");
    let filters = json["filters"]["file"].as_str().expect("a filter file");
    let filters = read(&format!("library-collection/{filters}"));
    assert_eq!(untwist_wasm::load_library_collection(&index, &filters), "");
}

fn modules(report: &RunReport) -> Vec<String> {
    (0..report.module_count())
        .filter_map(|index| report.module_code(index))
        .collect()
}

fn without_timings(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => map
            .into_iter()
            .filter(|(key, _)| !key.ends_with("_ms") && !key.ends_with("Ms"))
            .map(|(key, value)| (key, without_timings(value)))
            .collect(),
        serde_json::Value::Array(items) => items.into_iter().map(without_timings).collect(),
        other => other,
    }
}

fn untimed(report: &str) -> String {
    without_timings(serde_json::from_str(report).expect("a json report")).to_string()
}

fn fields(report: &RunReport) -> Vec<String> {
    [
        report.stdout(),
        report.stderr(),
        report.code().to_string(),
        report.limits(),
        untimed(&report.report_json()),
        report.bundle_json().unwrap_or_default(),
        report.decoded_strings_json(),
        report.links_json(),
        report.wasm_json(),
        report.svelte_json(),
    ]
    .into_iter()
    .chain(modules(report))
    .collect()
}

fn scanned(report: &RunReport) -> Vec<String> {
    let texts = std::iter::once(report.stdout()).chain(modules(report));
    let mut wanted: Vec<String> = Vec::new();
    for text in texts.filter(|text| !text.is_empty()) {
        let shas: Vec<String> =
            serde_json::from_str(&untwist_wasm::library_wanted(&text)).expect("a json list");
        for sha in shas {
            if !wanted.contains(&sha) {
                wanted.push(sha);
            }
        }
    }
    wanted
}

fn wanted(report: &RunReport) -> Vec<String> {
    serde_json::from_str(&report.library_wanted()).expect("a json list")
}

#[test]
fn a_report_wants_after_the_run_what_scanning_its_returned_texts_wants() {
    attach();
    let mut found = 0;
    for path in INPUTS {
        let source = String::from_utf8(read(path)).expect("utf-8");
        for flags in ["", "--unsafe"] {
            let plain = run_report_with_wasm(&source, flags, false, EXTRAS, &WasmFiles::new());
            let keyed = run_report_with_wasm(&source, flags, false, WITH_KEYS, &WasmFiles::new());
            assert_eq!(fields(&keyed), fields(&plain), "{path} {flags}");
            let expected = scanned(&plain);
            assert_eq!(wanted(&keyed), expected, "{path} {flags}");
            assert_eq!(wanted(&plain), expected, "{path} {flags}");
            found += expected.len();
        }
    }
    assert!(found > 0);
}
