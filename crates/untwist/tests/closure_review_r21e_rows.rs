use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const OBJECTS: &str = "simple-es5--object-spread-rest-1.js";

const ITERATORS: &str = "var $jscomp=$jscomp||{};$jscomp.scope={};$jscomp.arrayIteratorImpl=function(c){var d=0;return function(){return d<c.length?{done:!1,value:c[d++]}:{done:!0}}};$jscomp.arrayIterator=function(c){return{next:$jscomp.arrayIteratorImpl(c)}};$jscomp.makeIterator=function(c){var d=typeof Symbol!=\"undefined\"&&Symbol.iterator&&c[Symbol.iterator];if(d)return d.call(c);if(typeof c.length==\"number\")return $jscomp.arrayIterator(c);throw Error(String(c)+\" is not an iterable or ArrayLike\");};";

fn prelude() -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/closure")
        .join(OBJECTS);
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    let end = text
        .find("var base=")
        .expect("the fixture's program starts with var base=");
    text[..end].to_string()
}

fn program(body: &str) -> String {
    format!("{}\n{body}\n", prelude())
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

fn runs_like_node(label: &str, body: &str) {
    runs_like_node_in(&[false, true], label, program(body));
}

fn runs_like_node_in(lanes: &[bool], label: &str, text: String) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs = vec![(label.to_string(), text)];
    let run_safe = |text: &str| transformed(false, text);
    let run_unsafe = |text: &str| transformed(true, text);
    let mut modes: Vec<Mode<'_>> = Vec::new();
    if lanes.contains(&false) {
        modes.push(("default", &run_safe));
    }
    if lanes.contains(&true) {
        modes.push(("unsafe", &run_unsafe));
    }
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_member_read_after_an_array_pattern_waits_for_the_iterator_to_close() {
    runs_like_node_in(
        &[false],
        "array holder",
        format!("{ITERATORS}\nfunction f(){{var it={{[Symbol.iterator]:function(){{return{{next:function(){{return{{done:false,value:{{get d(){{console.log(\"get d\");return 1}}}}}}}},return:function(){{console.log(\"return\");return{{}}}}}}}}}};var [u]=it,d=u.d;return d}}console.log(f());"),
    );
}

#[test]
fn a_default_that_reads_its_parameter_keeps_the_assignment() {
    runs_like_node(
        "default reads the parameter",
        "function f(c){var d;[d=c,c]=c;return [Array.isArray(d),c].join()}console.log(f([undefined,2]));",
    );
}

#[test]
fn a_default_that_calls_a_body_function_keeps_the_assignment() {
    runs_like_node(
        "default calls a body function",
        "function f(c){var d;[c=g(),d]=c;function g(){return 7}return [c,d].join()}console.log(f([undefined,2]));",
    );
}

#[test]
fn a_default_that_reads_an_earlier_target_still_lifts() {
    let body = "function f(c){var d;[c,d=c]=c;return [c,d].join()}console.log(f([1]),f([1,2]));";
    let code = transformed(true, &program(body));
    assert!(code.contains("function f([c, d = c])"), "{code}");
    runs_like_node("default reads an earlier target", body);
}

#[test]
fn a_let_rest_target_stays_block_scoped() {
    runs_like_node(
        "let rest",
        "function f(s){if(s){var t=s,a=t.a,c=(0,$jscomp.assign)({},t);delete c.a;let o=c;console.log(JSON.stringify(o))}return typeof o}console.log(f({a:1,b:2}));",
    );
}

#[test]
fn a_spread_operand_in_its_dead_zone_throws_before_earlier_getters_run() {
    runs_like_node(
        "operand in its dead zone",
        "function f(){var a={get x(){console.log(\"get x\");return 1}};try{var r=(0,$jscomp.assign)({},a,b)}catch(e){console.log(e.name)}let b={}}f();",
    );
}
