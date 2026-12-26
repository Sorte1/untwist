use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{node_or_skip, printed_as_commonjs};

const CHECKED: [(&str, &str); 5] = [
    (
        "handed out in a branch",
        include_str!("data/checked_text/handed-out-in-a-branch.js"),
    ),
    (
        "handed out in a conditional",
        include_str!("data/checked_text/handed-out-in-a-conditional.js"),
    ),
    (
        "a callback inside the checker",
        include_str!("data/checked_text/callback-trap.js"),
    ),
    (
        "matched only by a dead branch",
        include_str!("data/checked_text/dead-branch.js"),
    ),
    (
        "matched only by a dead conditional",
        include_str!("data/checked_text/dead-ternary.js"),
    ),
];
const GENERATED: [(&str, &str); 3] = [
    (
        include_str!("data/checked_text/no-eval-0.18.8-flattened-uglify.js"),
        "settings 1 of 2\nlabel 2",
    ),
    (
        include_str!("data/checked_text/no-eval-0.28.5-control-uglify.js"),
        "grades low0 low3 mid6 high9\ncaught TypeError",
    ),
    (
        include_str!("data/checked_text/no-eval-0.20.4-strings-uglify.js"),
        "line AL-BE-GA-DE-\njoined alpha+beta+gamma+delta 2",
    ),
];

fn lanes() -> [(&'static str, Options); 4] {
    let default = Options::default();
    let unsafe_transforms = Options {
        unsafe_transforms: true,
        ..Options::default()
    };
    let only_unminified = Options {
        deobfuscate: false,
        ..Options::default()
    };
    let without_ternary_to_if = Options {
        disabled_passes: vec!["ternary-to-if"],
        ..Options::default()
    };
    [
        ("without ternary-to-if", without_ternary_to_if),
        ("default", default),
        ("unsafe", unsafe_transforms),
        ("no-deobfuscate", only_unminified),
    ]
}

fn lane_options(wanted: &str) -> Options {
    lanes()
        .into_iter()
        .find_map(|(lane, options)| (lane == wanted).then_some(options))
        .unwrap()
}

#[test]
fn a_debug_protection_that_tests_its_own_text_prints_like_node_in_every_lane() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let printed = |text: &str| printed_as_commonjs(&node, dir.path(), text).unwrap();
    for (shape, source) in CHECKED {
        let expected = printed(source);
        assert!(expected.contains("true true\ndone"), "{shape}: {expected}");
        for (lane, options) in lanes() {
            let out = Pipeline::new(options).run(source);
            assert_eq!(printed(out.code()), expected, "{shape} ({lane})");
        }
    }
}

#[test]
fn a_generated_no_eval_debug_protection_ends_in_every_lane() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let printed = |text: &str| printed_as_commonjs(&node, dir.path(), text).unwrap();
    for (source, start) in GENERATED {
        let expected = printed(source);
        assert!(expected.contains(start), "{expected}");
        for (lane, options) in lanes() {
            let out = Pipeline::new(options).run(source);
            assert_eq!(printed(out.code()), expected, "{start} ({lane})");
            let again = Pipeline::new(lane_options(lane)).run(out.code());
            assert_eq!(printed(again.code()), expected, "{start} ({lane}), twice");
        }
    }
}

const FRAME: &str = include_str!("data/checked_text/dead-branch.js");
const FRAME_BODY: &str =
    "if (false) {\n        return function () {};\n      }\n      return pick;";

const LAST_MATCHES: [&str; 11] = [
    r#"if ("ab" !== "cd") { return pick; } else { return function () {}; }"#,
    r#"return ("ab" === "cd" && function () {}) || pick;"#,
    r#"while (false) { pick(function () {}); } return pick;"#,
    r#"if ("ab" !== "cd") { return pick; } pick(function () {}); return 1;"#,
    r#"if (pick && "ab" === "cd") { pick(function () {}); } return pick;"#,
    r#"if ("ab" === "cd") { return 1; } else if ("ab" === "ce") { return function () {}; } else { return pick; }"#,
    r#"if ("ab" === "cd") { return function () {}; } if ("ab" === "ce") { return function () { return 1; }; } return pick;"#,
    r#"if ("ab" === "cd") { if ("ab" === "ce") { return function () {}; } return 2; } return pick;"#,
    r#"return (function () { return 5; })();"#,
    r#"if ("ab" === "cd") { return function () {}; } return pick + (function () { return 5; })();"#,
    r#"return pick(function () { var q = arguments.length > 0 && arguments[0] !== undefined ? arguments[0] : 1; return q; });"#,
];

fn framed(body: &str) -> String {
    let source = FRAME.replace(FRAME_BODY, body);
    assert_ne!(source, FRAME, "{body}");
    source
}

#[test]
fn the_last_match_in_a_checked_text_survives_every_pass() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let printed = |text: &str| printed_as_commonjs(&node, dir.path(), text).unwrap();
    for body in LAST_MATCHES {
        let source = framed(body);
        assert!(printed(&source).contains("true true\ndone"), "{body}");
        for (lane, options) in lanes() {
            let out = Pipeline::new(options).run(&source);
            assert!(
                printed(out.code()).contains("true true\ndone"),
                "{body} ({lane}): {}",
                out.code()
            );
            let again = Pipeline::new(lane_options(lane)).run(out.code());
            assert!(
                printed(again.code()).contains("true true\ndone"),
                "{body} ({lane}), twice: {}",
                again.code()
            );
        }
    }
}

#[test]
fn dead_code_goes_when_the_checked_text_keeps_another_match_or_nothing_checks_it() {
    let dead = r#"if ("ab" === "cd") { return function () {}; }"#;
    let kept = "pick.map(function () { return pick; });";
    let spare = framed(&format!("{dead} {kept} return pick;"));
    let unchecked = framed(&format!("{dead} return pick;")).replace("return check;", "return a;");
    let unmatched = framed(r#"if ("ab" === "cd") { return function (q) {}; } return pick;"#);
    for source in [spare, unchecked, unmatched] {
        let out = Pipeline::new(Options::default()).run(&source);
        assert!(!out.code().contains("\"cd\""), "{}", out.code());
        assert!(!out.code().contains("if (false)"), "{}", out.code());
    }
}
