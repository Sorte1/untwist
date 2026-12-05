use std::path::Path;

use untwist::{Options, Pipeline};
use untwist_testing::node::run;
use untwist_testing::node_rows::{self, node_or_skip, observed, Mode};

const ROWS: &str = include_str!("data/own_file_rows.txt");
const PAD: &str =
    "var _0x1a = [\"a\", \"b\"]; function pad(x) { if (x) { return 1; } else { return 2; } }";

const MODULE_ROWS: [(&str, &str); 9] = [
    (
        "url-import",
        "import { URL } from \"node:url\"; import { readFileSync } from \"node:fs\"; console.log(readFileSync(new URL(import.meta.url), \"utf8\").length);",
    ),
    (
        "process-import",
        "import process from \"node:process\"; import { readFileSync } from \"node:fs\"; console.log(readFileSync(process.argv[1], \"utf8\").length);",
    ),
    (
        "await-top",
        "import { readFile } from \"node:fs/promises\"; const t = await readFile(new URL(import.meta.url), \"utf8\"); let n = 0; for (const c of t) n++; console.log(n);",
    ),
    (
        "lines",
        "import { createReadStream } from \"node:fs\"; import { createInterface } from \"node:readline\"; let n = 0; const rl = createInterface({ input: createReadStream(import.meta.filename) }); rl.on(\"line\", () => { n++; }); rl.on(\"close\", () => { console.log(n); });",
    ),
    (
        "argv-import",
        "import { argv } from \"node:process\"; import { readFileSync } from \"node:fs\"; console.log(readFileSync(argv[1], \"utf8\").length);",
    ),
    (
        "process-namespace",
        "import * as P from \"node:process\"; import { readFileSync } from \"node:fs\"; console.log(readFileSync(P.argv[1], \"utf8\").length);",
    ),
    (
        "argv-renamed",
        "import { readFileSync } from \"node:fs\"; import { argv as a } from \"process\"; console.log(readFileSync(a[1], \"utf8\").length);",
    ),
    (
        "process-dynamic",
        "import fs from \"node:fs\"; const { argv } = await import(\"node:process\"); console.log(fs.readFileSync(argv[1], \"utf8\").length);",
    ),
    (
        "meta-dirname",
        "import { readFileSync } from \"node:fs\"; console.log(readFileSync(import.meta.dirname + \"/\" + \"program.mjs\", \"utf8\").length);",
    ),
];

const EXPORTED: &str = "import { readFileSync } from \"node:fs\"; export const text = readFileSync(import.meta.filename, \"utf8\");";
const IMPORTER: &str = "import { text } from \"./exported.mjs\"; console.log(text.length);";

fn rows() -> Vec<(String, String)> {
    ROWS.lines()
        .filter_map(|line| line.split_once('|'))
        .map(|(label, program)| (label.to_string(), program.to_string()))
        .collect()
}

fn transformed(options: &Options, source: &str) -> String {
    Pipeline::new(options.clone())
        .run(source)
        .code()
        .to_string()
}

fn lane(unsafe_transforms: bool, commonjs_goal: bool, module_goal: bool) -> Options {
    Options {
        unsafe_transforms,
        commonjs_goal,
        module_goal,
        ..Options::default()
    }
}

fn commonjs_lanes(commonjs_goal: bool) -> Vec<String> {
    let node = node_or_skip().expect("node");
    let programs = rows();
    let safe = lane(false, commonjs_goal, false);
    let unsafe_transforms = lane(true, commonjs_goal, false);
    let run_safe = |source: &str| transformed(&safe, source);
    let run_unsafe = |source: &str| transformed(&unsafe_transforms, source);
    let modes: [Mode<'_>; 2] = [("default", &run_safe), ("unsafe", &run_unsafe)];
    node_rows::commonjs_mismatches(&node, &programs, &modes)
}

fn printed_module(node: &Path, path: &Path, text: &str) -> String {
    std::fs::write(path, text).unwrap();
    run(node, path)
        .unwrap()
        .map_or("did not finish".to_string(), |out| observed(&out))
}

#[test]
fn an_input_named_cjs_that_reads_its_own_file_prints_what_node_prints() {
    if node_or_skip().is_none() {
        return;
    }
    assert_eq!(rows().len(), 83);
    let wrong = commonjs_lanes(true);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_input_named_js_that_reads_its_own_file_prints_what_node_prints_as_commonjs() {
    if node_or_skip().is_none() {
        return;
    }
    let wrong = commonjs_lanes(false);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_module_that_reads_its_own_file_prints_what_node_prints() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("program.mjs");
    let mut wrong = Vec::new();
    for (label, body) in MODULE_ROWS {
        let source = format!("{PAD}\n{body}");
        let before = printed_module(&node, &path, &source);
        for unsafe_transforms in [false, true] {
            let output = transformed(&lane(unsafe_transforms, false, true), &source);
            let after = printed_module(&node, &path, &output);
            if after != before {
                wrong.push(format!("{label} (unsafe {unsafe_transforms}): node printed {before:?}, untwist's output printed {after:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_module_whose_own_text_is_exported_prints_what_node_prints_in_its_importer() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let exported = dir.path().join("exported.mjs");
    let importer = dir.path().join("importer.mjs");
    let source = format!("{PAD}\n{EXPORTED}");
    std::fs::write(&importer, IMPORTER).unwrap();
    std::fs::write(&exported, &source).unwrap();
    let before = printed_module(&node, &importer, IMPORTER);
    for unsafe_transforms in [false, true] {
        let output = transformed(&lane(unsafe_transforms, false, true), &source);
        std::fs::write(&exported, &output).unwrap();
        let after = printed_module(&node, &importer, IMPORTER);
        assert_eq!(after, before, "unsafe {unsafe_transforms}");
    }
}
