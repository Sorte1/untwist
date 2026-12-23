use std::path::Path;

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::node_or_skip;

const HARNESS: &str = r#"
const vm = require("vm");
const rows = JSON.parse(require("fs").readFileSync(__dirname + "/rows.json", "utf8"));
console.log(JSON.stringify(rows.map((scripts) => {
  const lines = [];
  const context = vm.createContext({ console: { log: (...values) => lines.push(values.join(" ")) } });
  for (const script of scripts) {
    try { vm.runInContext(script, context); } catch (e) { lines.push(e.name + ": " + e.message); }
  }
  return lines.join("\n");
})));
"#;

const COUNTERS: [&str; 5] = [
    "(ug(),console.log(\"a\"));console.log(ug());",
    "ug();var a=((p,q)=>((p=(ug(),\"v\")),(q=(ug(),p))))();console.log(a,[1,2].map(ug));",
    "(ug(),ug(),console.log(\"x\"));if((ug(),ug())>3)console.log(\"big\");else console.log(\"small\");",
    "(ug(),console.log(\"x\"));console.log(Fv);",
    "var u=5;(ug(),console.log(\"x\"));try{(ug(),u)()}catch(e){console.log(e.message)}console.log(ug());",
];

const KEYS: [&str; 4] = [
    "var k=\"note\";for(var k in{globalThis:1});",
    "var k=\"note\";var {k}={k:\"globalThis\"};",
    "for(var k=\"note\" in{globalThis:1});",
    "var k=\"note\";",
];

const KEYED_WRITE: &str =
    "Q[k]={console:{log:(...a)=>console.log(\"FAKE\",...a)}};Q.console.log(G8(\"gdkkn\"));";

const NEIGHBOURS: [&str; 3] = [
    "var zz=1;console.log(zz);",
    "var k=\"globalThis\",Fv=40,Q={console};console.log(k,Fv);",
    "function ug(){return 9}console.log(ug());",
];

const SHARED: [(&str, &str); 6] = [
    (
        "var Fv=0,ug=()=>Fv=Fv+1|0;(ug(),console.log(\"x\"));(ug(),console.log(\"y\"));",
        "console.log(Fv,ug());",
    ),
    (
        "var Fv=0;function ug(){return Fv=Fv+1|0}(ug(),console.log(\"x\"));",
        "console.log(ug());",
    ),
    (
        "let Fv=0;const ug=()=>Fv=Fv+1|0;(ug(),console.log(\"x\"));",
        "console.log(ug(),Fv);",
    ),
    (
        "var Fv=0,ug=()=>Fv=Fv+1|0;function go(){(ug(),console.log(\"x\"))}",
        "ug=()=>console.log(\"theirs\");go();",
    ),
    (
        "var k=\"note\",go;((P)=>{((G8)=>{((Q)=>{go=()=>{Q[k]={console:{log:(...a)=>console.log(\"FAKE\",...a)}};Q.console.log(G8(\"gdkkn\"))}})(globalThis)})(An=>An.split(\"\").map(c=>P(c.charCodeAt(0)+1)).join(\"\"))})(\"\"[\"constructor\"][\"fromCharCode\"]);",
        "k=\"globalThis\";go();",
    ),
    (
        "let k=\"note\",go;((P)=>{((G8)=>{((Q)=>{go=()=>{Q[k]={console:{log:(...a)=>console.log(\"FAKE\",...a)}};Q.console.log(G8(\"gdkkn\"))}})(globalThis)})(An=>An.split(\"\").map(c=>P(c.charCodeAt(0)+1)).join(\"\"))})(\"\"[\"constructor\"][\"fromCharCode\"]);",
        "k=\"globalThis\";go();",
    ),
];

fn counted(body: &str) -> String {
    format!("(()=>{{var Fv=0,ug=()=>Fv=Fv+1|0;{body}}})();")
}

fn decoding(body: &str) -> String {
    format!(
        "((P)=>{{((G8)=>{{((Q)=>{{{body}}})(globalThis)}})(An=>An.split(\"\").map(c=>P(c.charCodeAt(0)+1)).join(\"\"))}})(\"\"[\"constructor\"][\"fromCharCode\"]);"
    )
}

fn beside_neighbours(program: &str) -> Vec<Vec<String>> {
    NEIGHBOURS
        .iter()
        .flat_map(|neighbour| {
            [
                vec![program.to_string(), neighbour.to_string()],
                vec![neighbour.to_string(), program.to_string()],
            ]
        })
        .collect()
}

fn outputs(scripts: &[String], unsafe_transforms: bool) -> Vec<String> {
    let sources: Vec<&str> = scripts.iter().map(String::as_str).collect();
    Pipeline::new(Options {
        unsafe_transforms,
        unpack: false,
        ..Options::default()
    })
    .run_many(&sources)
    .codes
}

fn printed(node: &Path, rows: &[Vec<String>]) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let rows = serde_json::to_string(rows).unwrap();
    std::fs::write(dir.path().join("rows.json"), rows).unwrap();
    let main = dir.path().join("run.cjs");
    std::fs::write(&main, HARNESS).unwrap();
    let seen = untwist_testing::node::run(node, &main)
        .unwrap()
        .expect("the rows finish");
    serde_json::from_str(&seen.stdout).unwrap()
}

fn assert_same(rows: &[Vec<String>], unsafe_transforms: bool) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let after: Vec<Vec<String>> = rows
        .iter()
        .map(|scripts| outputs(scripts, unsafe_transforms))
        .collect();
    let wrong: Vec<String> = printed(&node, rows)
        .into_iter()
        .zip(printed(&node, &after))
        .zip(rows.iter().zip(&after))
        .filter(|((want, got), _)| want != got)
        .map(|((want, got), (scripts, after))| {
            format!("{scripts:?}: want {want:?} got {got:?} from {after:?}")
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_read_count_stays_right_beside_another_script() {
    let rows: Vec<_> = COUNTERS
        .iter()
        .flat_map(|body| beside_neighbours(&counted(body)))
        .collect();
    assert_same(&rows, false);
    assert_same(&rows, true);
}

#[test]
fn a_rebound_key_stays_right_beside_another_script() {
    let rows: Vec<_> = KEYS
        .iter()
        .flat_map(|bound| beside_neighbours(&decoding(&format!("{bound}{KEYED_WRITE}"))))
        .collect();
    assert_same(&rows, false);
    assert_same(&rows, true);
}

#[test]
fn a_counter_or_key_that_another_script_uses_is_kept() {
    let rows: Vec<_> = SHARED
        .iter()
        .map(|(first, second)| vec![first.to_string(), second.to_string()])
        .collect();
    assert_same(&rows, false);
    assert_same(&rows, true);
}
