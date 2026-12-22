use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_unminify::untranspile::closure::prints::{
    named_key, record_for_tests, take_for_tests, FACTORIES, INERT, NAMED, RENAMED,
};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

const FOLDS_AFTER_THE_FIRST_ROUND: &str = "var sum = 1 + 1;\n";

fn prints_of(fixture: &Path) -> BTreeSet<String> {
    let source = std::fs::read_to_string(fixture)
        .unwrap_or_else(|err| panic!("read {}: {err}", fixture.display()));
    let kept = format!("{FOLDS_AFTER_THE_FIRST_ROUND}{source}");
    let mut seen = prints_of_source(&source);
    seen.extend(prints_of_source(&kept));
    seen
}

fn prints_of_source(source: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    for unsafe_transforms in [false, true] {
        let options = Options {
            unsafe_transforms,
            unpack: false,
            jsx: false,
            ..Options::default()
        };
        record_for_tests(true);
        Pipeline::new(options).run(source);
        seen.extend(take_for_tests());
        record_for_tests(false);
    }
    seen
}

#[test]
#[ignore = "a development aid: CLOSURE_PRINTS=<dir or file,...> prints the Closure runtime fingerprints"]
fn print_the_closure_runtime_fingerprints() {
    let Ok(targets) = std::env::var("CLOSURE_PRINTS") else {
        return;
    };
    for target in targets.split(',') {
        let path = root().join(target);
        let mut files: Vec<PathBuf> = if path.is_dir() {
            std::fs::read_dir(&path)
                .map(|entries| {
                    entries
                        .filter_map(Result::ok)
                        .map(|entry| entry.path())
                        .collect()
                })
                .unwrap_or_default()
        } else {
            vec![path]
        };
        files.retain(|file| file.extension().is_some_and(|extension| extension == "js"));
        files.sort();
        for file in files {
            println!("== {}", file.display());
            for line in prints_of(&file) {
                println!("{line}");
            }
        }
    }
}

fn fixtures() -> Vec<PathBuf> {
    let dir = root().join("fixtures/closure");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .collect()
        })
        .unwrap_or_default();
    files.retain(|file| file.extension().is_some_and(|extension| extension == "js"));
    files.sort();
    files
}

#[test]
fn every_known_closure_print_is_seen_in_the_fixtures() {
    let mut seen = BTreeSet::new();
    for file in fixtures() {
        for line in prints_of(&file) {
            let mut parts = line.split(' ');
            let kind = parts.next().unwrap_or_default().to_string();
            let name = parts.next().unwrap_or_default().to_string();
            let hash = parts.next().unwrap_or_default().to_string();
            seen.insert(format!("{kind} {name} {hash}"));
            seen.insert(format!("{kind} {hash}"));
            seen.insert(format!("{kind} {name}"));
            if kind == "named" {
                if let Ok(value) = u128::from_str_radix(hash.trim_start_matches("0x"), 16) {
                    seen.insert(format!("key {:#034x}", named_key(&name, value)));
                }
            }
        }
    }
    let mut missing = Vec::new();
    for known in NAMED {
        let line = format!("key {known:#034x}");
        if !seen.contains(&line) {
            missing.push(line);
        }
    }
    for known in RENAMED {
        let line = format!("renamed {:#034x}", known.hash);
        if !seen.contains(&line) {
            missing.push(line);
        }
    }
    for known in INERT {
        let line = format!("statement {known:#034x}");
        if !seen.contains(&line) {
            missing.push(line);
        }
    }
    for known in FACTORIES {
        let line = format!("factory {} {:#034x}", known.target, known.hash);
        if !seen.contains(&line) {
            missing.push(line);
        }
    }
    assert!(
        missing.is_empty(),
        "not seen in fixtures/closure: {missing:#?}"
    );
}
