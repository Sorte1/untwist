use untwist::{Options, Output, Pipeline};
use untwist_testing::node_rows::{node_or_skip, printed};

const READER: &str = "function b(c,d){c=c-0;var e=a();return e[c];}
console.log(b(0),b('0x1'),b(2));
";

const HELD_IN_AN_OBJECT: &str =
    "function a(){var o={};o.k='s1';var h=[o.k,'s2','9s0'];a=function(){return h;};return a();}
";

const DECODED_BY_A_BUILT_IN: &str =
    "function a(){var h=[atob('czE='),'s2','9s0'];a=function(){return h;};return a();}
";

const COPIED_WHEN_READ: &str = "function a(){var o={};o.k='s1';var h=[o.k,'s2','9s0'];a=function(){return h.slice();};return a();}
";

const REFUSED_ARRAY: &str =
    "function z(){var h=['t1','t2','t3'];z=function(){return h;};return z();}
console.log(typeof z);
";

const TESTED_ARRAY: &str = "console.log(typeof a);
";

const CHECKED_BESIDE_A_HELD_ARRAY: [&str; 4] = [
    include_str!("data/checked_text/held-guessed-branch.js"),
    include_str!("data/checked_text/held-guessed-nested-branch.js"),
    include_str!("data/checked_text/held-guessed-conditional-call.js"),
    include_str!("data/checked_text/held-used-outside.js"),
];

const LAYERS: usize = 9;
const MOST_ROUNDS: usize = 6;

fn run(source: &str, unsafe_transforms: bool) -> Output {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
}

fn rounds(out: &Output) -> usize {
    out.stages
        .iter()
        .filter(|stage| stage.stage == "prepare")
        .count()
}

fn prints_the_same(source: &str, output: &str) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let expected = printed(&node, dir.path(), source);
    let actual = printed(&node, dir.path(), output);
    assert!(
        expected.is_ok() && expected == actual,
        "{expected:?} vs {actual:?}"
    );
}

fn layered() -> String {
    let arrays = (0..LAYERS).map(|layer| {
        let first = match layer {
            0 => "'s0'".to_string(),
            _ => format!("b{}(0)", layer - 1),
        };
        format!(
            "function a{layer}(){{var o={{}};o.k={first};var h=[o.k,'t{layer}','u{layer}'];a{layer}=function(){{return h;}};return a{layer}();}}
function b{layer}(c,d){{c=c-0;var e=a{layer}();return e[c];}}
"
        )
    });
    let reads =
        (0..LAYERS).map(|layer| format!("console.log(b{layer}(0),b{layer}(1),b{layer}(2));\n"));
    arrays.chain(reads).collect()
}

#[test]
fn an_array_that_cleaning_an_object_uncovers_gets_one_more_round() {
    let source = format!("{HELD_IN_AN_OBJECT}{READER}");
    for unsafe_transforms in [false, true] {
        let out = run(&source, unsafe_transforms);
        assert_eq!(rounds(&out), 2, "{}", out.code());
        assert_eq!(
            out.code().trim_end(),
            "console.log(\"s1\", \"s2\", \"9s0\");"
        );
    }
}

#[test]
fn an_array_uncovered_without_cleaning_an_object_gets_no_more_rounds() {
    let source = format!("{DECODED_BY_A_BUILT_IN}{READER}");
    for unsafe_transforms in [false, true] {
        let out = run(&source, unsafe_transforms);
        assert!(
            out.code().contains("[\"s1\", \"s2\", \"9s0\"]"),
            "{}",
            out.code()
        );
        assert_eq!(rounds(&out), 1, "{}", out.code());
        prints_the_same(&source, out.code());
    }
}

#[test]
fn a_cleaned_object_without_a_string_array_gets_no_more_rounds() {
    let source = format!("{COPIED_WHEN_READ}{READER}");
    for unsafe_transforms in [false, true] {
        let out = run(&source, unsafe_transforms);
        assert!(
            out.code().contains("[\"s1\", \"s2\", \"9s0\"]"),
            "{}",
            out.code()
        );
        assert_eq!(rounds(&out), 1, "{}", out.code());
        prints_the_same(&source, out.code());
    }
}

#[test]
fn an_uncovered_array_beside_a_refused_one_gets_no_more_rounds() {
    let source = format!("{HELD_IN_AN_OBJECT}{READER}{REFUSED_ARRAY}");
    let out = run(&source, false);
    assert!(
        out.code().contains("[\"s1\", \"s2\", \"9s0\"]"),
        "{}",
        out.code()
    );
    assert_eq!(rounds(&out), 1, "{}", out.code());
    prints_the_same(&source, out.code());
}

#[test]
fn a_round_that_decodes_nothing_is_not_repeated() {
    let source = format!("{HELD_IN_AN_OBJECT}{TESTED_ARRAY}");
    for unsafe_transforms in [false, true] {
        let out = run(&source, unsafe_transforms);
        assert_eq!(rounds(&out), 2, "{}", out.code());
        assert!(out.code().contains("typeof a"), "{}", out.code());
        prints_the_same(&source, out.code());
    }
}

#[test]
fn arrays_that_every_round_uncovers_stop_at_the_round_limit() {
    let source = layered();
    let out = run(&source, true);
    assert_eq!(rounds(&out), MOST_ROUNDS, "{}", out.code());
    assert!(
        out.code().contains("console.log(\"s0\", \"t4\", \"u4\")"),
        "{}",
        out.code()
    );
    assert!(out.code().contains("console.log(b5(0)"), "{}", out.code());
    prints_the_same(&source, out.code());
}

#[test]
fn a_checked_text_keeps_its_match_when_the_extra_round_decodes_the_test_around_it() {
    for source in CHECKED_BESIDE_A_HELD_ARRAY {
        for unsafe_transforms in [false, true] {
            prints_the_same(source, run(source, unsafe_transforms).code());
        }
    }
}

#[test]
fn a_round_that_finds_the_array_takes_back_the_note_that_there_is_none() {
    let out = run(&format!("{HELD_IN_AN_OBJECT}{READER}"), false);
    let holds = |text: &str| out.notes.iter().any(|note| note.message.contains(text));
    assert!(holds("string array found: 3 entries"), "{:?}", out.notes);
    assert!(!holds("no string array found"), "{:?}", out.notes);
    let none = run("console.log(1);", false);
    assert!(
        none.notes
            .iter()
            .any(|note| note.message.contains("no string array found")),
        "{:?}",
        none.notes
    );
}
