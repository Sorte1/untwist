use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const FIXTURE: &str = "advanced-es5--async-generators-1.js";
const QUEUE_ERROR: &str = "no frames in executionQueue";
const TICKER: &str = "return f.yield(new S(0,d*10),3)";
const FIRST: &str = "T.prototype.first=function(){if(this.C)return this.C.frame;";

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
            "wrapper prototype written later",
            appended("U.prototype.next=U.prototype.next;"),
        ),
        (
            "wrapper read as a value",
            appended("console.log(typeof U);"),
        ),
        (
            "record read as a value",
            appended("console.log({} instanceof S);"),
        ),
        (
            "queue prototype listed",
            appended("for(var k in T.prototype);"),
        ),
        (
            "queue method changed",
            tampered(
                FIRST,
                "T.prototype.first=function(){if(this.C)return [this.C.frame];",
            ),
        ),
        (
            "makeAsyncIterator read as a value",
            appended("console.log(typeof R);"),
        ),
    ]
}

fn kept_every_wrapper(label: &str, code: &str) {
    assert!(code.contains(QUEUE_ERROR), "{label}: {code}");
    assert!(code.contains("new U("), "{label}: {code}");
    assert!(!code.contains("async function*"), "{label}: {code}");
}

#[test]
fn advanced_async_generators_become_async_generator_functions_under_unsafe() {
    let code = transformed(true, &fixture());
    assert!(code.contains("async function* ta(a)"), "{code}");
    assert!(code.contains("return async function* c()"), "{code}");
    assert!(code.contains("for await (g of a)"), "{code}");
    assert!(code.contains("(async function () {"), "{code}");
    assert!(!code.contains(QUEUE_ERROR), "{code}");
    assert!(!code.contains("AsyncGeneratorWrapper$ActionEnum"), "{code}");
}

#[test]
fn the_default_lane_keeps_advanced_async_generators() {
    let code = transformed(false, &fixture());
    kept_every_wrapper("default lane", &code);
}

#[test]
fn an_unproven_wrapper_runtime_keeps_every_async_generator() {
    for (label, text) in refusals() {
        kept_every_wrapper(label, &transformed(true, &text));
    }
}

#[test]
fn a_delegating_action_keeps_its_async_generator() {
    let text = tampered(TICKER, "return f.yield(new S(1,[d*10]),3)");
    let code = transformed(true, &text);
    assert!(code.contains("new S(1, [d * 10])"), "{code}");
    assert!(code.contains("async function* c()"), "{code}");
}

#[test]
fn a_thenable_yield_keeps_its_async_generator() {
    let text = tampered(TICKER, "return f.yield(new S(0,Promise.resolve(d*10)),3)");
    let code = transformed(true, &text);
    assert!(code.contains("new S(0, Promise.resolve(d * 10))"), "{code}");
}

#[test]
fn an_engine_read_outside_the_runtime_keeps_the_inlined_async_program() {
    let code = transformed(true, &appended("console.log(typeof L);"));
    assert!(!code.contains("(async function () {"), "{code}");
}

#[test]
fn advanced_async_generators_and_their_refusals_run_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let mut programs: Vec<(String, String)> = vec![
        ("async generators".to_string(), fixture()),
        (
            "delegating action".to_string(),
            tampered(TICKER, "return f.yield(new S(1,[d*10]),3)"),
        ),
        (
            "thenable yield".to_string(),
            tampered(TICKER, "return f.yield(new S(0,Promise.resolve(d*10)),3)"),
        ),
        (
            "engine read".to_string(),
            appended("console.log(typeof L);"),
        ),
    ];
    programs.extend(
        refusals()
            .into_iter()
            .map(|(label, text)| (label.to_string(), text)),
    );
    let run_unsafe = |text: &str| transformed(true, text);
    let modes: [Mode<'_>; 1] = [("unsafe", &run_unsafe)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
