use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{mismatches, node_or_skip};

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

fn code(source: &str, unsafe_transforms: bool) -> String {
    let options = Options {
        unsafe_transforms,
        ..Options::default()
    };
    Pipeline::new(options).run(source).code().to_string()
}

fn wrong(programs: &[(String, String)]) -> Vec<String> {
    let Some(node) = node_or_skip() else {
        return Vec::new();
    };
    mismatches(
        &node,
        programs,
        &[
            ("default", &|source| code(source, false)),
            ("unsafe", &|source| code(source, true)),
        ],
    )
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
    assert_eq!(wrong(&programs), Vec::<String>::new());
}

#[test]
fn uses_of_the_alias_inside_the_dead_branch_do_not_keep_the_object() {
    for dead in DEAD {
        let output = code(&local("T.s", dead), true);
        assert!(!output.contains("eq"), "{dead}: {output}");
    }
}
