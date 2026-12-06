use std::path::{Path, PathBuf};

use untwist_rename::library::collection::{shard_table, Collection};
use untwist_rename::library::registry::{attach, load_shard, use_builtin};
use untwist_rename::library::table::{current, Table};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/library-collection")
}

#[test]
fn shards_loaded_one_by_one_are_all_in_the_next_table_read() {
    let index = std::fs::read_to_string(fixture().join("collection.json")).expect("the index");
    let collection = Collection::parse(&index).expect("the index parses");
    let shards: Vec<_> = collection
        .packages()
        .iter()
        .flat_map(|package| package.shards.clone())
        .collect();
    assert!(shards.len() > 1, "the fixture has several shards");
    use_builtin(false);
    attach(collection, None);
    let mut expected = Vec::new();
    for shard in &shards {
        let bytes = std::fs::read(fixture().join(&shard.file)).expect("a shard");
        load_shard(&bytes).expect("the shard loads");
        expected.push(
            shard_table(shard, &bytes)
                .expect("a table")
                .into_collection(&Table::default()),
        );
    }
    assert_eq!(current().write("all"), Table::merge(expected).write("all"));
}
