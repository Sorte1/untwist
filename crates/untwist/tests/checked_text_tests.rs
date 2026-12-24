use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{node_or_skip, printed_as_commonjs};

const HANDED_OUT: &str = include_str!("data/checked_text/handed-out-in-a-branch.js");

fn lanes() -> [(&'static str, Options); 3] {
    let default = Options::default();
    let unsafe_transforms = Options {
        unsafe_transforms: true,
        ..Options::default()
    };
    let only_unminified = Options {
        deobfuscate: false,
        ..Options::default()
    };
    [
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
    let expected = printed(HANDED_OUT);
    assert!(expected.contains("true true\ndone"), "{expected}");
    for (lane, options) in lanes() {
        let out = Pipeline::new(options).run(HANDED_OUT);
        assert_eq!(printed(out.code()), expected, "{lane}");
    }
}
