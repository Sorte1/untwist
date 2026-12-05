use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use untwist::{Options, Output, Pipeline};
use untwist_unminify::untranspile::shapes;
use untwist_unminify::untranspile_ctors;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn untranspile_fixtures(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries =
        std::fs::read_dir(dir).unwrap_or_else(|err| panic!("read {}: {err}", dir.display()));
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            untranspile_fixtures(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "js") {
            out.push(path);
        }
    }
}

fn unsafe_options() -> Options {
    Options {
        unsafe_transforms: true,
        unpack: false,
        jsx: false,
        ..Options::default()
    }
}

fn untranspile_changes(out: &Output) -> Vec<(&'static str, u32)> {
    let names: Vec<&'static str> = untranspile_ctors()
        .iter()
        .map(|ctor| ctor().name())
        .collect();
    out.stages
        .iter()
        .flat_map(|stage| stage.per_pass.iter().copied())
        .filter(|(pass, changes)| *changes > 0 && names.contains(pass))
        .collect()
}

const ALLOWLIST: &str = "crates/untwist/tests/data/untranspile-idempotency-allowlist.txt";

type Shape = (String, String);

fn allowlist() -> BTreeMap<Shape, usize> {
    let path = root().join(ALLOWLIST);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("read {}: {err}", path.display()))
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let mut words = line.split_whitespace();
            let pass = words.next().unwrap_or_default().to_string();
            let shape = words.next().unwrap_or_default().to_string();
            let fixtures = words.next().and_then(|count| count.parse().ok());
            let fixtures = fixtures.unwrap_or_else(|| {
                panic!("malformed allowlist line (pass shape fixtures): {line}")
            });
            ((pass, shape), fixtures)
        })
        .collect()
}

fn assert_a_second_run_fires_no_untranspile_pass(
    path: &Path,
    allowed: &BTreeMap<Shape, usize>,
    seen: &mut BTreeSet<Shape>,
) {
    let source = std::fs::read_to_string(path)
        .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
    let pipeline = Pipeline::new(unsafe_options());
    let first = pipeline.run(&source);
    shapes::take();
    let second = pipeline.run(first.code());
    let mut fired = shapes::take();
    fired.retain(|(pass, shape), _| {
        let key = (pass.to_string(), shape.to_string());
        let listed = allowed.contains_key(&key);
        if listed {
            seen.insert(key);
        }
        !listed
    });
    assert!(
        fired.is_empty(),
        "{}: a second run fired untranspile shapes: {fired:?}",
        path.display()
    );
    let changed = untranspile_changes(&second);
    assert!(
        changed.is_empty(),
        "{}: a second run changed code through untranspile passes: {changed:?}",
        path.display()
    );
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "game.js twice; run with cargo test --release -p untwist --test untranspile_idempotence"
)]
fn running_untwist_on_its_own_output_fires_no_untranspile_pass() {
    let game = untwist_testing::real_world_path("game.js");
    let mut fixtures = Vec::new();
    untranspile_fixtures(&root().join("fixtures/untranspile"), &mut fixtures);
    let allowed = allowlist();
    let mut fired: BTreeMap<Shape, usize> = allowed.keys().map(|key| (key.clone(), 0)).collect();
    for file in &fixtures {
        let mut seen = BTreeSet::new();
        assert_a_second_run_fires_no_untranspile_pass(file, &allowed, &mut seen);
        for key in seen {
            *fired.entry(key).or_default() += 1;
        }
    }
    assert_eq!(
        fired, allowed,
        "{ALLOWLIST}: the number of fixtures whose second run fires each listed shape moved; \
         update the count or drop the line"
    );
    let Some(game) = game else {
        return;
    };
    let mut seen = BTreeSet::new();
    assert_a_second_run_fires_no_untranspile_pass(&game, &allowed, &mut seen);
    let game_only: Vec<&Shape> = allowed
        .iter()
        .filter(|(key, fixtures)| **fixtures == 0 && !seen.contains(*key))
        .map(|(key, _)| key)
        .collect();
    assert!(
        game_only.is_empty(),
        "{ALLOWLIST} names game.js shapes its second run no longer fires; drop them: {game_only:?}"
    );
}
