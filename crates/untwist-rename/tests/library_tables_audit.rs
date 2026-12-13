use std::path::{Path, PathBuf};

use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use untwist_core::semantic::build_scoping;
use untwist_rename::library::audit::{audit_tables_for_tests, table_checks_for_tests};
use untwist_rename::library::collection::Collection;
use untwist_rename::library::match_program;
use untwist_rename::library::registry::{attach, load, load_shard, use_builtin};
use untwist_rename::library::table::{current, inflate, LibraryTables};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn core_js_under_a_new_id() -> LibraryTables {
    let path = repo().join("crates/untwist-libraries-corejs/data/core-js.table.gz");
    let bytes = std::fs::read(path).expect("the core-js table");
    let text = inflate(&bytes).expect("the core-js table inflates");
    let renamed = text.replacen("\tcore-js", "\tcore-js-audit", 1);
    LibraryTables::from_text(&renamed).expect("the core-js table parses")
}

fn attach_the_fixture_collection() {
    let dir = repo().join("fixtures/library-collection");
    let index = std::fs::read_to_string(dir.join("collection.json")).expect("the index");
    let collection = Collection::parse(&index).expect("the index parses");
    let shard = collection.packages()[0].shards[0].file.clone();
    let bytes = std::fs::read(dir.join(shard)).expect("a shard");
    attach(collection, None);
    load_shard(&bytes).expect("the shard loads");
}

fn library_fixtures() -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(repo().join("fixtures/libraries"))
        .expect("the library fixtures")
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .flat_map(|dir| std::fs::read_dir(dir.path()).expect("a fixture folder"))
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "js"))
        .collect();
    files.sort();
    files
}

fn names_of(path: &Path) -> usize {
    let source = std::fs::read_to_string(path).expect("a fixture");
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, &source);
    let sem = build_scoping(&parsed.program);
    match_program(&parsed.program, &sem.scoping).names.len()
}

#[test]
fn the_tables_audit_agrees_over_the_built_in_core_js_and_collection_tables() {
    audit_tables_for_tests(true);
    let before = table_checks_for_tests();
    use_builtin(true);
    assert!(load(core_js_under_a_new_id()));
    attach_the_fixture_collection();
    assert!(!current().is_empty());
    let fixtures = library_fixtures();
    assert!(fixtures.len() > 20, "{}", fixtures.len());
    let named: usize = fixtures.iter().map(|path| names_of(path)).sum();
    assert!(named > 0);
    let checks = table_checks_for_tests() - before;
    assert!(checks >= 3, "{checks}");
    audit_tables_for_tests(false);
}
