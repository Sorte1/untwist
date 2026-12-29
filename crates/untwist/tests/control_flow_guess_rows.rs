use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{mismatches, node_or_skip, Mode};

const TABLE_KEY: &str = "yFvhq";
const OTHER_KEY: &str = "pQrsT";

const PROGRAM: &str = r#"function obfC(D) { var b = { bgWrN: "hAtQe", yFvhq: function (J, U) { return J + U; } }; var n = (function () { var d = true; return function (z, o) { var E = {}; E.jgHeF = b.bgWrN; E.IazZu = "siScr"; var N = E; var A = d ? function () { if (N.jgHeF === N.IazZu) { if (b) { return n; } } if (o) { var q = o.apply(z, arguments); o = null; return q; } } : function () {}; d = false; return A; }; })(); n(this, function () { console.log(b.yFvhq("hi ", D)); })(); } obfC("ada"); obfC("grace");"#;
const DEAD_USE: &str = "if (N.jgHeF === N.IazZu) { if (b) { return n; } }";

const SOLVED: [(&str, &str); 5] = [
    ("read-in-a-dead-test", DEAD_USE),
    (
        "returned-from-a-dead-branch",
        "if (N.jgHeF === N.IazZu) { return b; }",
    ),
    (
        "handed-out-in-a-dead-branch",
        "if (N.jgHeF === N.IazZu) { n(b); }",
    ),
    (
        "changed-in-a-dead-branch",
        "if (N.jgHeF === N.IazZu) { b.yFvhq = o; }",
    ),
    (
        "alias-in-a-dead-branch",
        "if (N.jgHeF === N.IazZu) { var u = b; if (u) { return n; } }",
    ),
];

const KEPT: [(&str, &str); 5] = [
    (
        "printed-in-a-branch-that-runs",
        "if (N.jgHeF !== N.IazZu) { if (D === \"grace\") { console.log(typeof b, Object.keys(b).length); } }",
    ),
    (
        "changed-in-a-branch-that-runs",
        "if (N.jgHeF !== N.IazZu) { if (D === \"grace\") { b.yFvhq = function (J, U) { return U + J; }; } }",
    ),
    (
        "read-in-a-function-that-runs",
        "console.log(Object.keys(b).length); if (N.jgHeF === N.IazZu) { return n; }",
    ),
    (
        "branch-the-input-decides",
        "if (D.length > 3) { console.log(Object.keys(b).join()); }",
    ),
    (
        "alias-in-a-branch-that-runs",
        "if (D.length > 3) { var u = b; console.log(Object.keys(u).join()); }",
    ),
];

fn code(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn program(used: &str) -> String {
    let source = PROGRAM.replace(DEAD_USE, used);
    assert!(source.contains(used));
    source
}

fn beside_an_object_used_outside_a_branch() -> String {
    let used = PROGRAM
        .replace("var n = (", "console.log(Object.keys(b).length); var n = (")
        .replace("obfC", "obfE")
        .replace(TABLE_KEY, OTHER_KEY);
    format!("{PROGRAM}\n{used}")
}

#[test]
fn the_unsafe_lane_resolves_an_object_whose_dead_use_hides_behind_another_object() {
    let left: Vec<_> = SOLVED
        .iter()
        .map(|(label, used)| (label, code(&program(used), true)))
        .filter(|(_, code)| code.contains(TABLE_KEY))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn the_unsafe_lane_keeps_an_object_that_may_be_used_whole() {
    let lost: Vec<_> = KEPT
        .iter()
        .map(|(label, used)| (label, code(&program(used), true)))
        .filter(|(_, code)| !code.contains(TABLE_KEY))
        .collect();
    assert!(lost.is_empty(), "{lost:?}");
}

#[test]
fn an_object_used_outside_a_branch_is_not_guessed_and_does_not_keep_another() {
    let code = code(&beside_an_object_used_outside_a_branch(), true);
    assert!(!code.contains(TABLE_KEY), "{code}");
    assert!(code.contains(OTHER_KEY), "{code}");
}

#[test]
fn guessing_that_a_use_is_dead_keeps_what_the_program_prints() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows: Vec<_> = SOLVED
        .iter()
        .chain(&KEPT)
        .map(|(label, used)| (label.to_string(), program(used)))
        .chain([(
            "beside-an-object-used-outside-a-branch".to_string(),
            beside_an_object_used_outside_a_branch(),
        )])
        .collect();
    let default_lane = |source: &str| code(source, false);
    let unsafe_lane = |source: &str| code(source, true);
    let modes: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = mismatches(&node, &rows, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
