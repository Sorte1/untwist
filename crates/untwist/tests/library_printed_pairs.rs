use untwist::libraries::keys_for;
use untwist::{Options, Pipeline};
use untwist_rename::library::collection::{
    bloom_file, exact_bloom_id, sha256_hex, Bloom, Collection, FileRef, Index,
};
use untwist_rename::library::registry;
use untwist_testing::{js_files_in, read_workspace_file};

const DIRS: [&str; 4] = [
    "fixtures/libraries/babel-helpers",
    "fixtures/libraries/tslib",
    "fixtures/library-collection/inputs",
    "fixtures/self-defending",
];

const NESTED_SEQUENCE_FIXTURES: [&str; 3] = [
    "medium--regenerator-3.js",
    "medium-no-scopeDeepen--mixed-1.js",
    "hard-only-opaquePredicate--classes-1.js",
];

const SOURCES: [&str; 4] = [
    "console.log(function (c, f, g) { return f((f(1), (f(2), g)), c); });",
    "console.log(function (a, b) { return [a - 7, b * (0 - 3), a === -1]; });",
    "var held = {}, seen; var own = function () { if (seen) return held; seen = 1, (held.a = 1, held = { b: held }); }();\nconsole.log(own);",
    "var a = {}, hasA, b, hasB;\n(function () { if (hasA) return a; hasA = 1; var own = function () { if (hasB) return b; hasB = 1; return b = Object.getOwnPropertyNames(Object.prototype).length; }(); a.count = own; return a; })();\nconsole.log(a);",
];

fn exact_collection() -> Collection {
    let json = read_workspace_file("fixtures/library-collection", "collection.json");
    let index: Index = serde_json::from_str(&json).expect("a collection index");
    let entries: Vec<(String, Bloom)> = index
        .packages
        .iter()
        .map(|package| (exact_bloom_id(&package.id), Bloom::with_pairs(&[(1, 1)])))
        .collect();
    let filters = bloom_file(&entries);
    let sha256 = sha256_hex(&filters);
    let index = Index {
        filters: Some(FileRef {
            file: format!("shards/{sha256}.utf"),
            sha256,
            bytes: filters.len() as u64,
        }),
        ..index
    };
    let json = serde_json::to_string(&index).expect("json");
    let mut collection = Collection::parse(&json).expect("a collection");
    collection.attach_filters(&filters).expect("exact filters");
    collection
}

fn compared_pairs(name: &str, source: &str, unsafe_transforms: bool) -> usize {
    let output = Pipeline::new(Options {
        unsafe_transforms,
        library_keys: true,
        ..Options::default()
    })
    .run(source);
    let stdout = format!("{}\n", output.code());
    let Some(printed) = output.library_keys.as_ref() else {
        return 0;
    };
    let keys = keys_for(&stdout);
    assert_eq!(printed.for_text(&stdout), Some(&keys), "{name}");
    keys.pairs.len()
}

#[test]
fn printed_pairs_are_the_pairs_of_the_printed_text_while_exact_filters_are_attached() {
    registry::attach(exact_collection(), None);
    assert!(registry::wants_pairs());
    let named = NESTED_SEQUENCE_FIXTURES.iter().map(|name| {
        (
            name.to_string(),
            read_workspace_file("fixtures/afterpack-options", name),
        )
    });
    let written = SOURCES
        .iter()
        .map(|source| (source.to_string(), source.to_string()));
    let inputs: Vec<(String, String)> = DIRS
        .iter()
        .flat_map(|dir| js_files_in(dir))
        .chain(named)
        .chain(written)
        .collect();
    let mut with_pairs = 0;
    for unsafe_transforms in [false, true] {
        for (name, source) in &inputs {
            with_pairs += usize::from(compared_pairs(name, source, unsafe_transforms) > 0);
        }
    }
    assert!(with_pairs > inputs.len(), "{with_pairs}");
}
