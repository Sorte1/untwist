use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const FIXTURE: &str = "advanced-es5--for-of-exits-1.js";
const FOLDED: &str = "for(;!Y.done&&Y.value!==1;Y=Oa.next());";
const MARKER: &str = "is not an iterable or ArrayLike";

fn fixture() -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/closure")
        .join(FIXTURE);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn transformed(unsafe_transforms: bool, text: &str) -> String {
    let options = Options {
        unsafe_transforms,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    Pipeline::new(options).run(text).code().to_string()
}

fn tampered(to: &str) -> String {
    let text = fixture();
    assert!(text.contains(FOLDED), "the fixture does not hold {FOLDED}");
    text.replacen(FOLDED, to, 1)
}

fn variants() -> Vec<(&'static str, String)> {
    vec![
        (
            "guard with a body",
            tampered("for(;!Y.done&&Y.value<5;Y=Oa.next())I.push(\"g\"+Y.value);"),
        ),
        (
            "guard that calls",
            tampered("for(;!Y.done&&I.push(Y.value)<30;Y=Oa.next());"),
        ),
        (
            "guard reading done",
            tampered("for(;!Y.done&&Y.value!==Y.done;Y=Oa.next());"),
        ),
        (
            "guard first",
            tampered("for(;Y.value!==1&&!Y.done;Y=Oa.next());"),
        ),
    ]
}

#[test]
fn a_loop_whose_break_is_folded_into_its_test_becomes_for_of() {
    let code = transformed(true, &fixture());
    assert!(!code.contains(MARKER), "{code}");
    assert!(!code.contains("Y.done"), "{code}");
    assert!(code.contains("=== 1) {\n    break;"), "{code}");
}

#[test]
fn a_guard_with_a_body_runs_before_the_body() {
    let code = transformed(true, &variants()[0].1);
    assert!(!code.contains(MARKER), "{code}");
    assert!(code.contains("< 5)) {\n    break;"), "{code}");
}

#[test]
fn a_guard_that_reads_more_of_the_step_keeps_its_loop() {
    for text in [variants()[2].1.clone(), variants()[3].1.clone()] {
        let code = transformed(true, &text);
        assert!(code.contains("finally"), "{code}");
    }
}

#[test]
fn the_default_lane_keeps_a_folded_loop() {
    let code = transformed(false, &fixture());
    assert!(code.contains("!Y.done && Y.value !== 1"), "{code}");
}

#[test]
fn folded_loops_and_their_refusals_run_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let mut programs: Vec<(String, String)> = vec![("for-of-exits".to_string(), fixture())];
    programs.extend(
        variants()
            .into_iter()
            .map(|(label, text)| (label.to_string(), text)),
    );
    let run_unsafe = |text: &str| transformed(true, text);
    let run_default = |text: &str| transformed(false, text);
    let modes: [Mode<'_>; 2] = [("unsafe", &run_unsafe), ("default", &run_default)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
