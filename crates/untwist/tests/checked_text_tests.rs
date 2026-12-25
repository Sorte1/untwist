use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{node_or_skip, printed_as_commonjs};

const CHECKED: [(&str, &str); 3] = [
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
];
const GENERATED: &str = include_str!("data/checked_text/no-eval-0.18.8-flattened-uglify.js");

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
    let expected = printed(GENERATED);
    assert!(expected.contains("settings 1 of 2\nlabel 2"), "{expected}");
    for (lane, options) in lanes() {
        let out = Pipeline::new(options).run(GENERATED);
        assert_eq!(printed(out.code()), expected, "{lane}");
    }
}
