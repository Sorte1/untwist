use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const FIXTURE: &str = "advanced-es5--class-builtins-1.js";
const SUPER_WRITE: &str = "a.o=e.prototype}";
const CONSTRUCT_PROBE: &str = "return new f instanceof f";
const STACK_CLASS: &str = "var I = class extends Array {";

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
            "superClass_ read",
            appended("console.log(typeof G.o);"),
        ),
        (
            "superClass_ named like a literal",
            tampered(SUPER_WRITE, "a.constructor=e.prototype}"),
        ),
        (
            "superClass_ named like an Object member",
            tampered(SUPER_WRITE, "a.toString=e.prototype}"),
        ),
        (
            "a second inherits",
            appended(
                "function M(a,e){a.prototype=n(e.prototype);a.prototype.constructor=a;if(A)A(a,e);else for(var f in e)if(f!=\"prototype\")if(Object.defineProperties){var k=Object.getOwnPropertyDescriptor(e,f);k&&Object.defineProperty(a,f,k)}else a[f]=e[f];a.o=e.prototype}console.log(typeof M);",
            ),
        ),
        (
            "construct helper changed",
            tampered(CONSTRUCT_PROBE, "return new f instanceof Object"),
        ),
        ("setPrototypeOf probe written later", appended("w=null;")),
        ("setPrototypeOf alias written", appended("A=null;")),
    ]
}

fn kept_every_class(label: &str, code: &str) {
    assert!(!code.contains("class extends"), "{label}: {code}");
    assert!(code.contains("function I()"), "{label}: {code}");
}

#[test]
fn advanced_builtin_subclasses_become_classes_under_unsafe() {
    let code = transformed(true, &fixture());
    assert!(code.contains("var G = class extends Error {"), "{code}");
    assert!(code.contains(STACK_CLASS), "{code}");
    assert!(code.contains("var K = class extends Map {"), "{code}");
    assert!(code.contains("super(a);"), "{code}");
    assert!(!code.contains("Reflect.construct"), "{code}");
    assert!(!code.contains("Cannot find global object"), "{code}");
    assert!(!code.contains("setPrototypeOf"), "{code}");
    assert!(!code.contains(".o = "), "{code}");
}

#[test]
fn the_default_lane_keeps_advanced_builtin_subclasses() {
    let code = transformed(false, &fixture());
    assert!(code.contains("B(I, Array);"), "{code}");
    assert!(!code.contains("class extends"), "{code}");
}

#[test]
fn an_unproven_class_runtime_keeps_every_class() {
    for (label, text) in refusals() {
        kept_every_class(label, &transformed(true, &text));
    }
}

#[test]
fn advanced_builtin_subclasses_and_their_refusals_run_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let mut programs: Vec<(String, String)> = vec![("class builtins".to_string(), fixture())];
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

#[test]
fn another_input_naming_the_renamed_inherits_keeps_every_class() {
    let options = Options {
        unsafe_transforms: true,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    let text = fixture();
    let sources = [text.as_str(), "console.log(typeof B);"];
    let code = Pipeline::new(options).run_many(&sources).codes.join("\n");
    assert!(!code.contains("class extends"), "{code}");
}
