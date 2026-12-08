use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

fn fixture(name: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/closure")
        .join(name);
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

fn tampered(name: &str, from: &str, to: &str) -> String {
    let text = fixture(name);
    assert!(text.contains(from), "{name} does not hold {from}");
    text.replacen(from, to, 1)
}

const GENERATORS: &str = "simple-es5--generators-1.js";
const ASYNC: &str = "simple-es5--async-await-1.js";
const CREATE: &str = "$jscomp.generator.createGenerator";
const RUNNER: &str = "asyncExecutePromiseGeneratorProgram";

#[test]
fn closure_generators_become_generator_functions_under_unsafe() {
    let code = transformed(true, &fixture(GENERATORS));
    assert!(code.contains("function* range(a, b, c)"), "{code}");
    assert!(code.contains("function* inner()"), "{code}");
    assert!(code.contains("yield* inner()"), "{code}");
    assert!(code.contains("function* thrower()"), "{code}");
    assert!(code.contains("} catch ("), "{code}");
    assert!(code.contains("} finally {"), "{code}");
    assert!(!code.contains(CREATE), "{code}");
    assert!(!code.contains("getNextAddressJsc"), "{code}");
}

#[test]
fn closure_async_programs_become_async_functions_under_unsafe() {
    let code = transformed(true, &fixture(ASYNC));
    assert!(code.contains("async function fetchTwice(a)"), "{code}");
    assert!(code.contains("await later("), "{code}");
    assert!(code.contains("async function guarded()"), "{code}");
    assert!(!code.contains(RUNNER), "{code}");
}

#[test]
fn the_default_lane_keeps_closure_generators() {
    let code = transformed(false, &fixture(GENERATORS));
    assert!(code.contains(CREATE), "{code}");
    assert!(!code.contains("function* range"), "{code}");
}

#[test]
fn a_program_that_reads_this_stays_a_state_machine() {
    let text = tampered(
        GENERATORS,
        "return b.getNextAddressJsc()==1?b.yield(\"first\",2)",
        "return b.getNextAddressJsc()==1?b.yield(this,2)",
    );
    let code = transformed(true, &text);
    assert!(code.contains("function inner()"), "{code}");
    assert!(code.contains(CREATE), "{code}");
}

#[test]
fn a_modified_context_method_keeps_every_generator() {
    let text = tampered(
        GENERATORS,
        "this.nextAddress=b;return{value:a}",
        "this.nextAddress=b;return{value:[a]}",
    );
    let code = transformed(true, &text);
    assert!(!code.contains("function* range"), "{code}");
}

#[test]
fn a_rebound_generator_name_stays_a_state_machine() {
    let text = format!(
        "{}\nrange = function () {{ return [].values(); }};\n",
        fixture(GENERATORS)
    );
    let code = transformed(true, &text);
    assert!(!code.contains("function* range"), "{code}");
    assert!(code.contains("function* inner()"), "{code}");
}

#[test]
fn restored_generators_still_run_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs: Vec<(String, String)> = vec![
        ("generators".to_string(), fixture(GENERATORS)),
        ("async".to_string(), fixture(ASYNC)),
        (
            "for-of-exits".to_string(),
            fixture("simple-es5--for-of-exits-1.js"),
        ),
    ];
    let run_unsafe = |text: &str| transformed(true, text);
    let modes: [Mode<'_>; 1] = [("unsafe", &run_unsafe)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_jump_that_skips_a_finally_block_keeps_the_state_machine() {
    let text = tampered(
        GENERATORS,
        "return b.setFinallyBlock(4),b.yield(\"try\",4)",
        "return b.setFinallyBlock(4),b.jumpTo(0)",
    );
    let code = transformed(true, &text);
    assert!(code.contains("function outer()"), "{code}");
    assert!(code.contains("function* range"), "{code}");
}

#[test]
fn a_jump_through_finally_blocks_keeps_the_state_machine() {
    let text = tampered(
        GENERATORS,
        "return b.setFinallyBlock(4),b.yield(\"try\",4)",
        "return b.setFinallyBlock(4),b.jumpThroughFinallyBlocks(7)",
    );
    let code = transformed(true, &text);
    assert!(code.contains("function outer()"), "{code}");
}

#[test]
fn a_kept_state_machine_leaves_a_note() {
    let text = tampered(
        GENERATORS,
        "return b.getNextAddressJsc()==1?b.yield(\"first\",2)",
        "return b.getNextAddressJsc()==1?b.yield(this,2)",
    );
    let options = Options {
        unsafe_transforms: true,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    let out = Pipeline::new(options).run(&text);
    let kept = out.notes.iter().any(|note| {
        note.message
            .contains("generator or async state machines kept")
    });
    assert!(kept, "{:?}", out.notes);
}
