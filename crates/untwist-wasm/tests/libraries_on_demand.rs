use std::path::{Path, PathBuf};

use untwist_wasm::report::run_report;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/library-collection")
}

fn read(path: &str) -> Vec<u8> {
    std::fs::read(fixture().join(path)).expect("a fixture file")
}

#[test]
fn a_page_that_delivers_no_shard_leaves_the_run_as_it_is_without_a_collection() {
    let source =
        String::from_utf8(read("inputs/eventemitter3.rollup-cjs.terser.js")).expect("utf-8");
    let alone = run_report(&source, "--unsafe", false).stdout();
    let index = String::from_utf8(read("collection.json")).expect("utf-8");
    let json: serde_json::Value = serde_json::from_str(&index).expect("json");
    let filters = json["filters"]["file"].as_str().expect("a filter file");
    assert!(untwist_wasm::load_library_collection_on_demand("{", &[]).contains("does not parse"));
    assert!(untwist_wasm::load_library_collection_on_demand(&index, &[]).contains("no filters"));
    assert_ne!(
        untwist_wasm::load_library_collection_on_demand(&index, b"not a filter"),
        ""
    );
    assert!(untwist::libraries::collection_status().is_none());
    assert_eq!(
        untwist_wasm::load_library_collection_on_demand(&index, &read(filters)),
        ""
    );
    assert_eq!(run_report(&source, "--unsafe", false).stdout(), alone);
    let failures: Vec<String> =
        serde_json::from_str(&untwist_wasm::library_failures()).expect("json");
    assert!(
        failures
            .iter()
            .any(|failure| failure.contains("the page did not deliver it")),
        "{failures:?}"
    );
    assert!(!untwist_wasm::library_tables().contains("eventemitter3"));
}
