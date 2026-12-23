use std::path::Path;

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::node_or_skip;
use untwist_unminify::notes::UNTRANSPILE_CLOSURE_SHARED;

type Row = (String, Vec<String>);

const PROGRAMS: [&str; 6] = [
    "map-simple.js",
    "map-advanced.js",
    "gen-simple.js",
    "gen-advanced.js",
    "inc-simple.js",
    "inc-advanced.js",
];

const PATCHES: [&str; 13] = [
    "var Map = undefined;",
    "function Map() { this.size = 99; } Map.prototype.get = function () { return this; };",
    "class Map { constructor() { this.size = 99; } }",
    "let Set = undefined;",
    "var Symbol = undefined;",
    "var Promise = undefined;",
    "Array.prototype.includes = undefined;",
    "Object.is = undefined;",
    "delete globalThis.Map;",
    "globalThis[\"M\" + \"ap\"] = undefined;",
    "Array.prototype[Symbol.iterator] = function () { return [][\"values\"].call([9]); };",
    "var define = Object.defineProperty; Object.defineProperty = function (o, k, d) { return define(o, k, d); };",
    "function reset() { Map = undefined; } reset();",
];

const REPLACEMENTS: [&str; 6] = [
    "var NAME = VALUE;",
    "function NAME() {}",
    "let NAME = VALUE;",
    "globalThis.NAME = VALUE;",
    "Object.defineProperty(globalThis, \"NAME\", { get: function () { return VALUE; }, set: function () {} });",
    "NAME = VALUE;",
];

const MINE: &str = "function (a) { console.log(\"mine\", a); }";

const HARNESS: &str = r#"
const vm = require("vm");
const rows = JSON.parse(require("fs").readFileSync(__dirname + "/rows.json", "utf8"));
const show = (value) => { try { return String(value); } catch (e) { return typeof value; } };
console.log(JSON.stringify(rows.map((texts) => {
  const lines = [];
  const log = (...values) => lines.push(values.map(show).join(" "));
  const context = vm.createContext({ console: { log } });
  for (const text of texts) {
    try { vm.runInContext(text, context); } catch (e) { lines.push("THROW " + (e && e.name)); }
  }
  return lines.join("\n");
})));
"#;

fn data(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/closure_r23b")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn outputs(unsafe_transforms: bool, inputs: &[String]) -> Vec<String> {
    let options = Options {
        unsafe_transforms,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    let sources: Vec<&str> = inputs.iter().map(String::as_str).collect();
    Pipeline::new(options).run_many(&sources).codes
}

fn printed(node: &Path, rows: &[Vec<String>]) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("rows.json"),
        serde_json::to_string(rows).unwrap(),
    )
    .unwrap();
    let main = dir.path().join("run.cjs");
    std::fs::write(&main, HARNESS).unwrap();
    let seen = untwist_testing::node::run(node, &main)
        .unwrap()
        .expect("the rows finish");
    serde_json::from_str(&seen.stdout).unwrap()
}

fn assert_same(rows: &[Row], unsafe_transforms: bool) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let before: Vec<Vec<String>> = rows.iter().map(|(_, inputs)| inputs.clone()).collect();
    let after: Vec<Vec<String>> = before
        .iter()
        .map(|inputs| outputs(unsafe_transforms, inputs))
        .collect();
    let wrong: Vec<String> = printed(&node, &before)
        .into_iter()
        .zip(printed(&node, &after))
        .zip(rows)
        .filter(|((want, got), _)| want != got)
        .map(|((want, got), (label, _))| format!("{label}: want {want:?} got {got:?}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn patched_rows() -> Vec<Row> {
    let mut rows = Vec::new();
    for program in PROGRAMS {
        let text = data(program);
        for patch in PATCHES {
            let mid = "var between = 1;".to_string();
            for (order, inputs) in [
                ("before", vec![patch.to_string(), text.clone()]),
                ("after", vec![text.clone(), patch.to_string()]),
                (
                    "first of three",
                    vec![patch.to_string(), mid.clone(), text.clone()],
                ),
                (
                    "last of three",
                    vec![mid.clone(), text.clone(), patch.to_string()],
                ),
            ] {
                rows.push((format!("{program} {order} {patch}"), inputs));
            }
        }
    }
    rows
}

fn replaced_rows() -> Vec<Row> {
    let mut rows = Vec::new();
    for (program, name, value) in [
        (
            "inc-simple.js",
            "$jscomp",
            format!("{{ polyfill: {MINE} }}"),
        ),
        ("inc-advanced.js", "l", MINE.to_string()),
        ("map-advanced.js", "v", MINE.to_string()),
    ] {
        let text = data(program);
        for form in REPLACEMENTS {
            let other = form.replace("NAME", name).replace("VALUE", &value);
            rows.push((
                format!("{program} before {form}"),
                vec![other.clone(), text.clone()],
            ));
            rows.push((format!("{program} after {form}"), vec![text.clone(), other]));
        }
        let reset = format!("function reset() {{ {name} = {value}; }}");
        let late = match name {
            "$jscomp" => "$jscomp.polyfill",
            other => other,
        };
        rows.push((
            format!("{program} replaced by a call"),
            vec![
                reset,
                format!("{text}\nreset();\n{late}(\"Map\", function (a) {{ return a; }}, \"es6\", \"es3\");\n"),
            ],
        ));
    }
    rows
}

#[test]
fn a_built_in_that_another_script_patches_keeps_its_polyfill_in_the_default_lane() {
    assert_same(&patched_rows(), false);
}

#[test]
fn a_built_in_that_another_script_patches_keeps_its_polyfill_under_unsafe() {
    assert_same(&patched_rows(), true);
}

#[test]
fn a_runtime_that_another_script_replaces_is_kept_in_the_default_lane() {
    assert_same(&replaced_rows(), false);
}

#[test]
fn a_runtime_that_another_script_replaces_is_kept_under_unsafe() {
    assert_same(&replaced_rows(), true);
}

#[test]
fn polyfills_still_go_beside_a_script_that_patches_nothing() {
    for program in ["map-simple.js", "map-advanced.js"] {
        let codes = outputs(false, &["var mine = 1;".to_string(), data(program)]);
        assert!(!codes[1].contains("(\"Map\""), "{}", codes[1]);
    }
}

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/closure")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

const PAIRS: [(&str, [&str; 2], usize); 2] = [
    (
        "simple",
        ["simple-es5--for-of-1.js", "simple-es5--spread-1.js"],
        13,
    ),
    (
        "advanced",
        [
            "advanced-es5--class-extends-1.js",
            "advanced-es5--generators-1.js",
        ],
        4,
    ),
];

fn names_a_built_in(line: &str) -> bool {
    line.split_once("(\"")
        .and_then(|(_, rest)| rest.split_once("\", "))
        .is_some_and(|(name, factory)| {
            name.starts_with(|first: char| first.is_ascii_uppercase())
                && (factory.starts_with("function") || factory.ends_with(") => {"))
        })
}

fn registrations(code: &str) -> usize {
    code.lines()
        .filter(|line| !line.starts_with(' ') && names_a_built_in(line))
        .count()
}

#[test]
fn two_closure_files_in_one_run_keep_their_polyfills() {
    for (label, files, kept) in PAIRS {
        let inputs = files.map(fixture).to_vec();
        for unsafe_transforms in [false, true] {
            let found: usize = outputs(unsafe_transforms, &inputs)
                .iter()
                .map(|code| registrations(code))
                .sum();
            assert_eq!(found, kept, "{label} unsafe={unsafe_transforms}");
        }
    }
}

#[test]
fn two_closure_files_print_the_same_when_run_together_or_one_at_a_time() {
    let Some(node) = node_or_skip() else {
        return;
    };
    for (label, files, _) in PAIRS {
        let inputs = files.map(fixture).to_vec();
        let alone: Vec<String> = inputs
            .iter()
            .flat_map(|input| outputs(false, std::slice::from_ref(input)))
            .collect();
        let seen = printed(
            &node,
            &[inputs.clone(), outputs(false, &inputs), alone.clone()],
        );
        assert_eq!(seen[1], seen[0], "{label} together");
        assert_eq!(seen[2], seen[0], "{label} one at a time");
        let left: usize = alone.iter().map(|code| registrations(code)).sum();
        assert_eq!(left, 0, "{label} one at a time");
    }
}

fn shared_notes(inputs: &[String]) -> Vec<String> {
    let sources: Vec<&str> = inputs.iter().map(String::as_str).collect();
    let options = Options {
        unpack: false,
        ..Options::default()
    };
    Pipeline::new(options)
        .run_many(&sources)
        .notes
        .into_iter()
        .map(|note| note.message)
        .filter(|message| message.starts_with(UNTRANSPILE_CLOSURE_SHARED))
        .collect()
}

#[test]
fn a_kept_runtime_names_the_input_that_is_the_reason() {
    let closure = data("map-advanced.js");
    let harmless = "var mine = 1;".to_string();
    let patch = "var Promise = undefined;".to_string();
    let notes = shared_notes(&[harmless.clone(), closure.clone(), patch]);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].ends_with("the first such input is input 3"),
        "{notes:?}"
    );
    assert!(shared_notes(&[harmless, closure]).is_empty());
}
