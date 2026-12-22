use std::path::Path;

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const FIXTURES: [&str; 4] = [
    "simple-es5--for-of-exits-1.js",
    "simple-es5--generators-1.js",
    "advanced-es5--for-of-exits-1.js",
    "advanced-es5--generators-1.js",
];
const ASSIGNED: &str = "o[Symbol.iterator] = ";

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/closure")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn transformed(text: &str) -> String {
    let options = Options {
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    Pipeline::new(options).run(text).code().to_string()
}

fn with_runtime(program: &str) -> String {
    let text = fixture(FIXTURES[1]);
    let end = text.find("function range(").expect("the user code starts");
    format!("{}\n{program}\n", &text[..end])
}

fn labelled(programs: &[(&str, &str)]) -> Vec<(String, String)> {
    programs
        .iter()
        .map(|(label, text)| (label.to_string(), with_runtime(text)))
        .collect()
}

fn merged() -> Vec<(String, String)> {
    labelled(&[
        (
            "an empty object",
            "var o={};o[Symbol.iterator]=function(){return[1,2].values()};for(var x of o)console.log(x);console.log(Object.keys(o).length);",
        ),
        (
            "an object with members and a second symbol",
            "var o={a:1};o[Symbol.iterator]=function(){return this.a};o[Symbol.asyncIterator]=function(){return 2};console.log(Object.keys(o).join(),Object.getOwnPropertySymbols(o).length);",
        ),
    ])
}

const SETTER: &str = "Object.defineProperty(Object.prototype,Symbol.iterator,{set:function(v){console.log(\"set\")},configurable:true})";
const AFTER: &str = "var o={};o[Symbol.iterator]=function(){return 1};console.log(Object.getOwnPropertySymbols(o).length);";

fn reached_through_the_global_object() -> Vec<(String, String)> {
    [
        "globalThis.$jscomp$extra();",
        "globalThis[\"$jscomp$extra\"]();",
        "globalThis[\"$jscomp$\"+\"extra\"]();",
        "globalThis.globalThis.$jscomp$extra();",
        "(0,globalThis).$jscomp$extra();",
        "(function(){this.$jscomp$extra()})();",
        "[1].forEach(globalThis.$jscomp$extra);",
    ]
    .iter()
    .map(|call| {
        let program = format!("var $jscomp$extra=function(){{{SETTER}}};\n{call}\n{AFTER}");
        (call.to_string(), with_runtime(&program))
    })
    .collect()
}

fn kept() -> Vec<(String, String)> {
    labelled(&[
        (
            "a prototype with a setter",
            "var p={};Object.defineProperty(p,Symbol.iterator,{set:function(){console.log(\"set\")}});var o={__proto__:p};o[Symbol.iterator]=function(){return 1};console.log(Reflect.ownKeys(o).length);",
        ),
        (
            "a setter on Object.prototype",
            "Object.defineProperty(Object.prototype,Symbol.iterator,{set:function(){console.log(\"set\")},configurable:!0});var o={};o[Symbol.iterator]=function(){return 1};console.log(Reflect.ownKeys(o).length);",
        ),
        (
            "a setter on Object.prototype reached through a value",
            "var q={},r=q.__proto__;r.__defineSetter__(Symbol.iterator,function(){console.log(\"set\")});var o={};o[Symbol.iterator]=function(){return 1};console.log(Reflect.ownKeys(o).length);",
        ),
        (
            "a setter in the literal",
            "var o={set a(v){}};o[Symbol.iterator]=function(){return 1};console.log(Reflect.ownKeys(o).length);",
        ),
        (
            "a local Symbol",
            "(function(Symbol){var o={};o[Symbol.iterator]=function(){return 1};console.log(Object.keys(o).join())})({iterator:\"k\"});",
        ),
    ])
}

fn assigns_at_top_level(line: &str) -> bool {
    !line.starts_with(' ') && line.contains("[Symbol.iterator] = ")
}

#[test]
fn a_symbol_iterator_member_moves_into_its_literal_in_the_default_lane() {
    for name in FIXTURES {
        let code = transformed(&fixture(name));
        assert!(!code.lines().any(assigns_at_top_level), "{name}: {code}");
    }
    for (label, text) in merged() {
        let code = transformed(&text);
        assert!(!code.contains(ASSIGNED), "{label}: {code}");
    }
}

#[test]
fn a_member_another_setter_could_take_stays_an_assignment() {
    for (label, text) in kept()
        .into_iter()
        .chain(reached_through_the_global_object())
    {
        let code = transformed(&text);
        assert!(code.contains(ASSIGNED), "{label}: {code}");
    }
}

#[test]
fn every_program_runs_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let mut programs = merged();
    programs.extend(kept());
    programs.extend(reached_through_the_global_object());
    programs.extend(FIXTURES.map(|name| (name.to_string(), fixture(name))));
    let modes: [Mode<'_>; 1] = [("default", &transformed)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
