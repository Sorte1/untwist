use std::path::Path;

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::node_or_skip;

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
