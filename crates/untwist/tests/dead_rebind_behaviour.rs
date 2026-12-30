use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{mismatches, node_or_skip, Mode};

const GLOBAL_ALIAS: &str = "var sink;
OPEN
  let c = {};
  c.eq = function (a, b) { return a === b; };
  c.s = \"x\";
  var T = c;
  sink = function () {
    if (T.eq(T.s, \"x\")) { console.log(\"live\"); } else { c = console.log(\"write ran\"); }
  };
CLOSE
CHANGE
sink();
";

const LOCAL: &str = "function outer() {
  var c = {};
  c.eq = function (a, b) { return a === b; };
  c.add = function (a, b) { return a + b; };
  c.s = \"x\";
  var T = c;
  return function (k) {
    if (T.eq(T.s, TESTED)) { k(\"live\"); } else { DEAD }
  };
}
outer()(function (text) { console.log(text); });
";

const PRINTED: &str = "console.log(text);";
const PRINTED_WITHOUT_INFERRED_NAMES: &str = r#"console.log(Object(text) === text ? Object.keys(text).map(function (key) { var v = text[key]; return key + ":" + (typeof v === "function" ? "function/" + v.length + "/" + (v.name === "" || v.name === key ? "name-ok" : v.name) + "/" + Object.keys(v).join("+") : JSON.stringify(v)); }).join() + "|" + Object.getOwnPropertyNames(text).join() + "|" + (Object.getPrototypeOf(text) === Object.prototype) + "|" + text.add(text.s, 1) + text.eq(1, 1) + text.eq(1, 2) : text);"#;

const CHANGES: [&str; 6] = [
    "globalThis.T.s = \"y\";",
    "globalThis.T = { eq: function () { return false; }, s: 1 };",
    "this.T.s = \"y\";",
    "globalThis[\"T\"].s = \"y\";",
    "(function () { return this; })().T.s = \"y\";",
    "new Function(\"T.s = 'zz'\")();",
];

const BLOCKS: [(&str, &str); 3] = [
    ("{", "}"),
    ("try {", "} catch (e) {}"),
    ("if (console.log) {", "}"),
];

const DEAD: [&str; 6] = [
    "c = true;",
    "c = T.add(T, T.s);",
    "c = true; k(T);",
    "T.s = \"y\"; c = T;",
    "delete T.s; c = 1;",
    "c = function () { T.eq = c; };",
];

const REPEATED: [(&str, &str); 5] = [
    (
        "after the branch",
        "if (T.eq(T.s, \"x\")) { k(\"live\"); } else { DEAD } DEAD k(typeof c); k(String(T.s));",
    ),
    (
        "in a finally",
        "try { if (T.eq(T.s, \"x\")) { k(\"live\"); return; } else { DEAD } } finally { DEAD k(typeof c); k(String(T.s)); }",
    ),
    (
        "after a label",
        "out: { if (T.eq(T.s, \"x\")) { k(\"live\"); break out; } else { DEAD } } DEAD k(typeof c); k(String(T.s));",
    ),
    (
        "in a later switch case",
        "switch (T.s) { case \"x\": if (T.eq(T.s, \"x\")) { k(\"live\"); } else { DEAD } case \"y\": DEAD k(typeof c); k(String(T.s)); }",
    ),
    (
        "in the next round of a loop",
        "for (var i = 0; i < 3; i++) { if (T.eq(T.s, \"x\")) { k(\"live\"); } else { DEAD k(\"dead ran\"); } if (i === 0) { T.s = \"y\"; } } k(typeof c); k(String(T.s));",
    ),
];

const REPEATABLE_DEAD: [&str; 4] = [
    "c = true;",
    "c = true; k(typeof T);",
    "T.s = \"y\"; c = T;",
    "delete T.s; c = 1;",
];

const TESTED_BRANCH: &str = "if (T.eq(T.s, TESTED)) { k(\"live\"); } else { DEAD }";

fn repeated(body: &str, dead: &str) -> String {
    LOCAL.replace(TESTED_BRANCH, body).replace("DEAD", dead)
}

fn code(source: &str, unsafe_transforms: bool) -> String {
    let options = Options {
        unsafe_transforms,
        ..Options::default()
    };
    Pipeline::new(options).run(source).code().to_string()
}

fn wrong_in(programs: &[(String, String)], modes: &[Mode<'_>]) -> Vec<String> {
    let Some(node) = node_or_skip() else {
        return Vec::new();
    };
    mismatches(&node, programs, modes)
}

const DEFAULT_LANE: Mode<'static> = ("default", &|source| code(source, false));
const UNSAFE_LANE: Mode<'static> = ("unsafe", &|source| code(source, true));

fn wrong(programs: &[(String, String)]) -> Vec<String> {
    wrong_in(programs, &[DEFAULT_LANE, UNSAFE_LANE])
}

fn without_function_names(programs: &[(String, String)]) -> Vec<(String, String)> {
    programs
        .iter()
        .map(|(label, source)| {
            let printed = source.replace(PRINTED, PRINTED_WITHOUT_INFERRED_NAMES);
            assert_ne!(&printed, source);
            (label.clone(), printed)
        })
        .collect()
}

fn local(tested: &str, dead: &str) -> String {
    LOCAL.replace("TESTED", tested).replace("DEAD", dead)
}

#[test]
fn a_write_behind_an_alias_the_global_object_reaches_prints_like_its_input() {
    let programs: Vec<(String, String)> = BLOCKS
        .iter()
        .flat_map(|(open, close)| {
            CHANGES.iter().map(move |change| {
                let source = GLOBAL_ALIAS
                    .replace("OPEN", open)
                    .replace("CLOSE", close)
                    .replace("CHANGE", change);
                (format!("{open} {change}"), source)
            })
        })
        .collect();
    assert_eq!(wrong(&programs), Vec::<String>::new());
}

#[test]
fn a_dead_or_live_write_beside_a_local_alias_prints_like_its_input() {
    let programs: Vec<(String, String)> = DEAD
        .iter()
        .flat_map(|dead| {
            ["\"x\"", "\"z\""].map(|tested| (format!("{tested} {dead}"), local(tested, dead)))
        })
        .collect();
    let default_lane = wrong_in(&programs, &[DEFAULT_LANE]);
    assert_eq!(default_lane, Vec::<String>::new());
    let unnamed = without_function_names(&programs);
    assert_eq!(wrong(&unnamed), Vec::<String>::new());
}

#[test]
fn uses_of_the_alias_inside_the_dead_branch_do_not_keep_the_object() {
    for dead in DEAD {
        let output = code(&local("T.s", dead), true);
        assert!(!output.contains("eq"), "{dead}: {output}");
    }
}

#[test]
fn a_dead_use_that_runs_again_elsewhere_prints_like_its_input_control() {
    assert!(LOCAL.contains(TESTED_BRANCH));
    let programs: Vec<(String, String)> = REPEATED
        .iter()
        .flat_map(|(place, body)| {
            REPEATABLE_DEAD.map(|dead| (format!("{place}: {dead}"), repeated(body, dead)))
        })
        .collect();
    assert_eq!(wrong(&programs), Vec::<String>::new());
}

const SINK: &str = "function sink(o) { o.s = \"y\"; }\n";

const LIVE_ALIAS_USES: [(&str, &str); 5] = [
    (
        "after the branch",
        "if (T.eq(T.s, \"x\")) { k(\"live\"); } else { DEAD } sink(T); k(String(T.s));",
    ),
    (
        "in a finally",
        "try { if (T.eq(T.s, \"x\")) { k(\"live\"); return; } else { DEAD } } finally { sink(T); k(String(T.s)); }",
    ),
    (
        "after a label",
        "out: { if (T.eq(T.s, \"x\")) { k(\"live\"); break out; } else { DEAD } } sink(T); k(String(T.s));",
    ),
    (
        "in a later switch case",
        "switch (T.s) { case \"x\": if (T.eq(T.s, \"x\")) { k(\"live\"); } else { DEAD } case \"y\": sink(T); k(String(T.s)); }",
    ),
    (
        "in the next round of a loop",
        "for (var i = 0; i < 2; i++) { if (T.eq(T.s, \"x\")) { k(\"live\"); } else { DEAD k(\"dead ran\"); } sink(T); } k(String(T.s));",
    ),
];

#[test]
fn a_live_use_of_the_alias_alone_prints_like_its_input_control() {
    let programs: Vec<(String, String)> = LIVE_ALIAS_USES
        .iter()
        .flat_map(|(place, body)| {
            ["c = true; sink(T);", "c = k(1); sink(T);"].map(|dead| {
                let source = format!("{SINK}{}", repeated(body, dead));
                (format!("{place}: {dead}"), source)
            })
        })
        .collect();
    assert_eq!(wrong(&programs), Vec::<String>::new());
}
