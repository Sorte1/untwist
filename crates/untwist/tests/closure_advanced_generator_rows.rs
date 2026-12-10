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

fn appended(name: &str, tail: &str) -> String {
    format!("{}\n{tail}\n", fixture(name))
}

const GENERATORS: &str = "advanced-es5--generators-1.js";
const ASYNC: &str = "advanced-es5--async-await-1.js";
const SPREAD: &str = "advanced-es5--spread-1.js";
const RUNNING: &str = "Generator is already running";
const YIELD_METHOD: &str = "z.prototype.yield=function(a,b){this.i=b;return{value:a}}";
const JUMP_METHOD: &str = "z.prototype.o=function(a){this.i=a}";
const LOOPS_FOREVER: &str = "jumpTo writes the received value";
const INNER: &str = "return b.i==1?b.yield(\"first\",2)";

fn kept_every_generator(code: &str) {
    assert!(!code.contains("function* L()"), "{code}");
    assert!(!code.contains("function* M()"), "{code}");
    assert!(code.contains(RUNNING), "{code}");
}

fn refusals() -> Vec<(String, String)> {
    vec![
        (
            "changed yield".to_string(),
            tampered(
                GENERATORS,
                YIELD_METHOD,
                "z.prototype.yield=function(a,b){this.i=b;return{value:[a]}}",
            ),
        ),
        (
            LOOPS_FOREVER.to_string(),
            tampered(
                GENERATORS,
                JUMP_METHOD,
                "z.prototype.o=function(a){this.A=a}",
            ),
        ),
        (
            "prototype written later".to_string(),
            appended(
                GENERATORS,
                "z.prototype.o=z.prototype.U;console.log([].concat(l(K(0,3))).join());",
            ),
        ),
        (
            "prototype listed".to_string(),
            appended(
                GENERATORS,
                "var keys=[];for(var k in z.prototype)keys.push(k);console.log(keys.length>0);",
            ),
        ),
        (
            "engine prototype written".to_string(),
            appended(GENERATORS, "C.prototype.C=C.prototype.v;"),
        ),
        (
            "create rebound".to_string(),
            appended(GENERATORS, "if(typeof H!=\"function\")H=null;"),
        ),
    ]
}

#[test]
fn advanced_generators_become_generator_functions_under_unsafe() {
    let code = transformed(true, &fixture(GENERATORS));
    assert!(code.contains("function* L()"), "{code}");
    assert!(code.contains("function* M()"), "{code}");
    assert!(code.contains("function* Q()"), "{code}");
    assert!(code.contains("yield* L()"), "{code}");
    assert!(code.contains("} finally {"), "{code}");
    assert!(code.contains("} catch ("), "{code}");
}

#[test]
fn advanced_async_programs_become_async_functions_and_the_runtime_goes() {
    let code = transformed(true, &fixture(ASYNC));
    assert!(code.contains("async function P(a)"), "{code}");
    assert!(code.contains("async function Q()"), "{code}");
    assert!(code.contains("await O(a)"), "{code}");
    assert!(!code.contains(RUNNING), "{code}");
    assert!(!code.contains("getNextAddressJsc"), "{code}");
}

#[test]
fn a_generator_behind_an_inlined_create_becomes_a_generator_function() {
    let code = transformed(true, &fixture(SPREAD));
    assert!(code.contains("function* N()"), "{code}");
    assert!(!code.contains(RUNNING), "{code}");
}

#[test]
fn the_default_lane_keeps_advanced_generators() {
    let code = transformed(false, &fixture(GENERATORS));
    kept_every_generator(&code);
}

#[test]
fn an_unproven_advanced_runtime_keeps_every_generator() {
    for (label, text) in refusals() {
        let code = transformed(true, &text);
        assert!(!code.contains("function* L()"), "{label}: {code}");
        assert!(code.contains(RUNNING), "{label}: {code}");
    }
}

#[test]
fn a_program_reading_another_context_field_stays_a_state_machine() {
    let text = tampered(GENERATORS, INNER, "return b.i==1?b.yield(b.j,2)");
    let code = transformed(true, &text);
    assert!(!code.contains("function* L()"), "{code}");
    assert!(code.contains("function* M()"), "{code}");
}

#[test]
fn a_context_call_the_runtime_does_not_prove_stays_a_state_machine() {
    let text = tampered(GENERATORS, INNER, "return b.i==1?b.T(2)");
    let code = transformed(true, &text);
    assert!(!code.contains("function* L()"), "{code}");
    assert!(code.contains("function* Q()"), "{code}");
}

#[test]
fn advanced_generators_and_their_refusals_run_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let mut programs: Vec<(String, String)> = vec![
        ("generators".to_string(), fixture(GENERATORS)),
        ("async".to_string(), fixture(ASYNC)),
        (
            "other field".to_string(),
            tampered(GENERATORS, INNER, "return b.i==1?b.yield(b.j,2)"),
        ),
    ];
    programs.extend(
        refusals()
            .into_iter()
            .filter(|(label, _)| label != LOOPS_FOREVER),
    );
    let run_unsafe = |text: &str| transformed(true, text);
    let modes: [Mode<'_>; 1] = [("unsafe", &run_unsafe)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
