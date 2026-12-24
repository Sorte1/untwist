#![allow(dead_code)]

use untwist::{Options, Pipeline};
use untwist_testing::node::run;
use untwist_testing::node_rows::{node_or_skip, observed};

pub const HOST: &str = r#"
for (const name of ["window", "self", "frames", "top", "parent"]) {
  Object.defineProperty(globalThis, name, { value: globalThis, writable: true, configurable: true });
}
globalThis.document = { get defaultView() { return globalThis; } };
globalThis.ownerDocument = document;
let handlers = [];
globalThis.listen = (handler) => { handlers.push(handler); };
globalThis.dispatch = () => { handlers.forEach((handler) => handler(event())); };
const event = () => ({
  view: globalThis,
  target: globalThis,
  relatedTarget: globalThis,
  composedPath: () => [document, globalThis],
});
"#;

pub const OUT: &str = r#"console.log(JSON.parse('{"a":1}').a);"#;
pub const FAKE: &str = "{ parse: () => ({ a: 9 }) }";

pub fn outputs(scripts: &[String]) -> Vec<String> {
    let sources: Vec<&str> = scripts.iter().map(String::as_str).collect();
    Pipeline::new(Options {
        unpack: false,
        ..Options::default()
    })
    .run_many(&sources)
    .codes
}

pub fn page(rows: &[Vec<String>]) -> String {
    let rows = serde_json::to_string(rows).unwrap();
    let host = serde_json::to_string(HOST).unwrap();
    format!(
        "const vm = require(\"vm\");\nfor (const scripts of {rows}) {{\n  const lines = [];\n  const context = vm.createContext({{ atob, console: {{ log: (...a) => lines.push(a.join(\" \")) }} }});\n  vm.runInContext({host}, context);\n  for (const script of scripts) {{\n    try {{ vm.runInContext(script, context); }} catch (e) {{ lines.push(\"THROW \" + (e && e.name)); }}\n  }}\n  console.log(JSON.stringify(lines));\n}}\n"
    )
}

pub fn printed(node: &std::path::Path, rows: &[Vec<String>]) -> Vec<String> {
    let temp = tempfile::tempdir().unwrap();
    let main = temp.path().join("page.cjs");
    std::fs::write(&main, page(rows)).unwrap();
    let out = run(node, &main).unwrap().expect("the page ends");
    observed(&out).lines().map(str::to_string).collect()
}

pub fn assert_none_throws(rows: &[Vec<String>]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let lines = printed(&node, rows);
    let thrown = lines.iter().filter(|line| line.contains("THROW")).count();
    assert_eq!(thrown, 0, "{lines:?}");
}

pub fn assert_same(rows: &[Vec<String>]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let folded: Vec<Vec<String>> = rows.iter().map(|row| outputs(row)).collect();
    let before = printed(&node, rows);
    let after = printed(&node, &folded);
    assert!(before.len() >= rows.len(), "{before:?}");
    let wrong: Vec<String> = rows
        .iter()
        .zip(before.iter().zip(&after))
        .filter(|(_, (before, after))| before != after)
        .map(|(row, (before, after))| format!("{before} became {after}: {row:#?}"))
        .collect();
    assert!(
        wrong.is_empty(),
        "{} of {} wrong\n{}",
        wrong.len(),
        rows.len(),
        wrong.join("\n")
    );
}

pub const FOLDED: &str = "console.log(1)";

pub fn folds(scripts: &[&str]) -> bool {
    let scripts: Vec<String> = scripts.iter().map(|text| text.to_string()).collect();
    outputs(&scripts).iter().any(|code| code.contains(FOLDED))
}

pub const HELPED: &str = "((o, k, v) => { o[k] = v; })(SRC, \"JSON\", FAKE);";

pub fn written(write: &str, source: &str) -> String {
    write.replace("SRC", source).replace("FAKE", FAKE)
}

pub fn split(parts: &[String]) -> Vec<Vec<String>> {
    let out = format!("const out = () => {OUT}");
    vec![
        vec![format!("{}\n{OUT}", parts.join("\n"))],
        vec![parts.join("\n"), OUT.to_string()],
        [parts, &[OUT.to_string()]].concat(),
        [&[out], parts, &["out();".to_string()]].concat(),
    ]
}
