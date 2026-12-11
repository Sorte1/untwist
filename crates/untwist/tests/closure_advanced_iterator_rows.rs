use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const FIXTURE: &str = "advanced-es5--destructuring-1.js";
const REST_PUSH: &str = "E.push(D.value)";
const CLOSE_CALL: &str = "R.call(N)";
const ASSIGN_OWN: &str = "Object.prototype.hasOwnProperty.call(e,f)";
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

fn tampered(from: &str, to: &str) -> String {
    let text = fixture();
    assert!(text.contains(from), "the fixture does not hold {from}");
    text.replacen(from, to, 1)
}

fn appended(tail: &str) -> String {
    format!("{}\n{tail}\n", fixture())
}

fn refusals() -> Vec<(&'static str, String)> {
    vec![
        (
            "rest loop pushing something else",
            tampered(REST_PUSH, "E.push(D.done)"),
        ),
        (
            "close calling another object",
            tampered(CLOSE_CALL, "R.call(O)"),
        ),
        ("close copy read later", appended("console.log(typeof Q);")),
        (
            "assign helper changed",
            tampered(
                ASSIGN_OWN,
                "Object.prototype.propertyIsEnumerable.call(e,f)",
            ),
        ),
    ]
}

#[test]
fn advanced_destructuring_runs_become_patterns_under_unsafe() {
    let code = transformed(true, &fixture());
    assert!(
        code.contains("var [ka, , la = 10, ...E] = [1, 2, undefined, 4, 5];"),
        "{code}"
    );
    assert!(code.contains("...pa } = {"), "{code}");
    assert!(
        code.contains("for (const value of [[1, \"one\"], [2, \"two\"]])"),
        "{code}"
    );
    assert!(code.contains("var [{ id: ua, X: [, va] }] = [{"), "{code}");
    assert!(!code.contains(MARKER), "{code}");
}

#[test]
fn the_default_lane_keeps_advanced_iterator_loops() {
    let code = transformed(false, &fixture());
    assert!(code.contains("finally"), "{code}");
    assert!(code.contains(MARKER), "{code}");
}

#[test]
fn a_rest_loop_that_pushes_something_else_stays_a_loop() {
    let code = transformed(true, &tampered(REST_PUSH, "E.push(D.done)"));
    assert!(code.contains("E.push(D.done)"), "{code}");
}

#[test]
fn an_inlined_close_that_closes_something_else_keeps_its_loop() {
    for text in [
        tampered(CLOSE_CALL, "R.call(O)"),
        appended("console.log(typeof Q);"),
    ] {
        let code = transformed(true, &text);
        assert!(code.contains("finally"), "{code}");
    }
}

#[test]
fn a_changed_assign_helper_keeps_its_deletes() {
    let text = tampered(
        ASSIGN_OWN,
        "Object.prototype.propertyIsEnumerable.call(e,f)",
    );
    let code = transformed(true, &text);
    assert!(code.contains("delete "), "{code}");
}

#[test]
fn advanced_iterator_runs_and_their_refusals_run_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let mut programs: Vec<(String, String)> = vec![("destructuring".to_string(), fixture())];
    programs.extend(
        refusals()
            .into_iter()
            .map(|(label, text)| (label.to_string(), text)),
    );
    let run_unsafe = |text: &str| transformed(true, text);
    let run_default = |text: &str| transformed(false, text);
    let modes: [Mode<'_>; 2] = [("unsafe", &run_unsafe), ("default", &run_default)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
