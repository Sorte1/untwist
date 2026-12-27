use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_unminify::untranspile::identify::{
    record_prints_for_tests, take_prints_for_tests, SeenPrint, Size,
};
use untwist_unminify::untranspile::shapes::{known, variants, BARE_HASHES};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn modes() -> [Options; 2] {
    let shell = |unsafe_transforms| Options {
        unsafe_transforms,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    [shell(false), shell(true)]
}

fn last_per_name(prints: Vec<SeenPrint>) -> Vec<SeenPrint> {
    let mut last: Vec<SeenPrint> = Vec::new();
    for print in prints {
        last.retain(|kept| kept.name != print.name);
        last.push(print);
    }
    last
}

fn source_of(fixture: &str) -> String {
    let path = root().join(fixture);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()))
}

fn prints_of(fixture: &str) -> Vec<SeenPrint> {
    prints_in(&source_of(fixture))
}

fn prints_in(source: &str) -> Vec<SeenPrint> {
    let mut seen = Vec::new();
    for options in modes() {
        record_prints_for_tests(true);
        Pipeline::new(options).run(source);
        seen.extend(last_per_name(take_prints_for_tests()));
        record_prints_for_tests(false);
    }
    seen
}

#[test]
fn every_known_variant_is_seen_in_the_fixture_it_names() {
    let fixtures: BTreeSet<&str> = variants().map(|variant| variant.fixture).collect();
    for fixture in fixtures {
        let seen = prints_of(fixture);
        for variant in variants().filter(|variant| variant.fixture == fixture) {
            assert!(
                seen.iter().any(|print| print.hash == variant.hash
                    && print.params == variant.params
                    && print.statements == variant.statements
                    && print.lead == variant.lead
                    && print.focus == variant.focus),
                "{:?} {:#034x} is not seen in {fixture}; seen: {seen:#?}",
                variant.kind,
                variant.hash
            );
        }
    }
}

fn behind_undefined(source: &str) -> String {
    source
        .replace("this && this.__", "undefined && undefined.__")
        .replace("this&&this.__", "undefined&&undefined.__")
}

fn helper_name(source: &str, symbol: &str) -> Option<String> {
    let compact: String = source.split_whitespace().collect();
    [
        format!("{symbol}=this&&this."),
        format!("{symbol}=(this&&this."),
    ]
    .iter()
    .find_map(|start| compact.split_once(start.as_str()))
    .map(|(_, rest)| {
        rest.chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect()
    })
}

fn bare_rows() -> BTreeSet<(u128, u128, String)> {
    let fixtures: BTreeSet<&str> = variants().map(|variant| variant.fixture).collect();
    let mut rows = BTreeSet::new();
    for fixture in fixtures {
        let source = source_of(fixture);
        let bare = behind_undefined(&source);
        if bare == source {
            continue;
        }
        let without = prints_in(&bare);
        for shared in prints_in(&source) {
            let Some(name) = helper_name(&source, &shared.name) else {
                continue;
            };
            if !variants().any(|variant| variant.hash == shared.hash) {
                continue;
            }
            rows.extend(
                without
                    .iter()
                    .filter(|print| print.name == shared.name && print.hash != shared.hash)
                    .map(|print| (print.hash, shared.hash, name.clone())),
            );
        }
    }
    rows
}

#[test]
fn the_table_of_bare_functions_is_sorted_without_repeats() {
    assert!(BARE_HASHES.windows(2).all(|pair| pair[0].0 < pair[1].0));
}

#[test]
fn every_known_variant_is_found_by_its_hash_and_size() {
    for variant in variants() {
        let size = Size {
            params: variant.params,
            statements: variant.statements,
            lead: variant.lead,
            focus: variant.focus,
        };
        assert!(known(variant.hash, size).is_some_and(|it| it.hash == variant.hash));
        assert!(known(variant.hash ^ 1, size).is_none());
    }
}

#[test]
fn every_typescript_variant_is_known_by_its_bare_function() {
    let known: BTreeSet<(u128, u128, String)> = BARE_HASHES
        .iter()
        .map(|(bare, shared, name)| (*bare, *shared, name.to_string()))
        .collect();
    let rows = bare_rows();
    let printed: Vec<String> = rows
        .iter()
        .map(|(bare, shared, name)| format!("({bare:#034x}, {shared:#034x}, \"{name}\"),"))
        .collect();
    assert_eq!(known, rows, "the table should be:\n{}", printed.join("\n"));
}

#[test]
#[ignore = "a development aid: UNTRANSPILE_PRINTS=<fixture> prints every candidate helper's fingerprint"]
fn print_the_candidate_fingerprints_of_a_fixture() {
    let Ok(fixtures) = std::env::var("UNTRANSPILE_PRINTS") else {
        return;
    };
    for fixture in fixtures.split(',') {
        let mut lines = BTreeSet::new();
        for print in prints_of(fixture) {
            lines.insert(format!(
                "{} {:#034x} params {} statements {} lead {} focus {} tokens {} external {:?}",
                print.name,
                print.hash,
                print.params,
                print.statements,
                print.lead,
                print.focus,
                print.tokens,
                print.external
            ));
        }
        println!("== {fixture}");
        for line in lines {
            println!("{line}");
        }
    }
}
