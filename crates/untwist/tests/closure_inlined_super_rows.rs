use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const FIXTURE: &str = "advanced-es5--class-extends-1.js";
const PARENT: &str = "function u(a){this.name=a}";
const CHILD: &str = "function v(a,b){this.name=a;this.h=b}";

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

fn variants() -> Vec<(&'static str, String)> {
    vec![
        (
            "parent body differs",
            tampered(PARENT, "function u(a){this.name=a+\"!\"}"),
        ),
        (
            "second parameter forwarded",
            tampered(CHILD, "function v(b,a){this.name=a;this.h=b}"),
        ),
        (
            "parameter written later",
            tampered(CHILD, "function v(a,b){this.name=a;this.h=b;a=0}"),
        ),
        (
            "parent reads arguments",
            tampered(PARENT, "function u(a){this.name=arguments[0]}").replacen(
                CHILD,
                "function v(a,b){this.name=arguments[0];this.h=b}",
                1,
            ),
        ),
    ]
}

#[test]
fn a_child_constructor_holding_its_parents_body_calls_super() {
    let code = transformed(true, &fixture());
    assert!(code.contains("var v = class extends u {"), "{code}");
    assert!(code.contains("super(a);\n    this.h = b;"), "{code}");
}

#[test]
fn a_child_forwarding_its_second_parameter_names_it_in_super() {
    let code = transformed(true, &variants()[1].1);
    assert!(code.contains("super(a);\n    this.h = b;"), "{code}");
}

#[test]
fn a_prefix_that_is_not_the_parents_body_keeps_the_function() {
    for index in [0, 2, 3] {
        let code = transformed(true, &variants()[index].1);
        assert!(code.contains("function v("), "{code}");
    }
}

#[test]
fn inlined_parent_constructors_run_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let mut programs: Vec<(String, String)> = vec![("class-extends".to_string(), fixture())];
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
