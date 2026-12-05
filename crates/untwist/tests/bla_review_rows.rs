use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const ROWS: &str = include_str!("data/bla_review_rows.txt");

const ACCESSOR_SETUP: &str = r#"var n = 0;
var evil = { valueOf: function () { return n++ > 2 ? 7 : 0; } };
Object.defineProperty(globalThis, "x", { get: function () { return n++ === 0 ? 1 : evil; }, set: function () {}, configurable: true });
"#;

const ACCESSOR_READER: &str = r#"var x;
function judged() {
  const c = typeof x === "number" ? x : 5;
  if ((c | 1) >>> 0 < (c ^ 1) >>> 0) { return "T"; }
  return "F";
}
console.log(judged());
"#;

fn lane(source: &str, unsafe_transforms: bool, commonjs_goal: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        commonjs_goal,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn rows() -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = Vec::new();
    for line in ROWS.lines() {
        match (line.strip_prefix("=== "), rows.last_mut()) {
            (Some(label), _) => rows.push((label.to_string(), String::new())),
            (None, Some((_, program))) => {
                program.push_str(line);
                program.push('\n');
            }
            (None, None) => {}
        }
    }
    rows
}

fn two_scripts(setup: &str, reader: &str) -> String {
    let [setup, reader] = [setup, reader].map(|text| serde_json::to_string(text).unwrap());
    format!("const vm = require('vm');\nvm.runInThisContext({setup});\nvm.runInThisContext({reader});\n")
}

#[test]
fn every_review_row_prints_what_node_prints_as_commonjs_in_both_lanes() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs = rows();
    assert_eq!(programs.len(), 22);
    let commonjs = |source: &str| lane(source, false, true);
    let commonjs_unsafe = |source: &str| lane(source, true, true);
    let runs: [Mode<'_>; 2] = [("default", &commonjs), ("unsafe", &commonjs_unsafe)];
    let wrong = node_rows::commonjs_mismatches(&node, &programs, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_review_row_prints_what_node_prints_as_commonjs_or_script_in_both_lanes() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let script = |source: &str| lane(source, false, false);
    let script_unsafe = |source: &str| lane(source, true, false);
    let runs: [Mode<'_>; 2] = [("default", &script), ("unsafe", &script_unsafe)];
    let wrong = node_rows::mismatches(&node, &rows(), &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_typeof_guard_on_a_script_global_reads_it_once_after_another_script_made_it_an_accessor() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("untwist-bla-review-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let before =
        node_rows::printed_as_commonjs(&node, &dir, &two_scripts(ACCESSOR_SETUP, ACCESSOR_READER));
    for unsafe_transforms in [false, true] {
        let reader = lane(ACCESSOR_READER, unsafe_transforms, false);
        let after =
            node_rows::printed_as_commonjs(&node, &dir, &two_scripts(ACCESSOR_SETUP, &reader));
        assert_eq!(after, before, "unsafe {unsafe_transforms}: {reader}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
