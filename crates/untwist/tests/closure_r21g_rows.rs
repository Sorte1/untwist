mod common;

use std::path::{Path, PathBuf};

use common::scaling::assert_scales_linearly;
use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const RUNTIME: &str = "var $jscomp=$jscomp||{};$jscomp.scope={};$jscomp.arrayIteratorImpl=function(c){var d=0;return function(){return d<c.length?{done:!1,value:c[d++]}:{done:!0}}};$jscomp.arrayIterator=function(c){return{next:$jscomp.arrayIteratorImpl(c)}};$jscomp.makeIterator=function(c){var d=typeof Symbol!=\"undefined\"&&Symbol.iterator&&c[Symbol.iterator];if(d)return d.call(c);if(typeof c.length==\"number\")return $jscomp.arrayIterator(c);throw Error(String(c)+\" is not an iterable or ArrayLike\");};$jscomp.arrayFromIterator=function(c){for(var d,e=[];!(d=c.next()).done;)e.push(d.value);return e};";

const SITE: &str = "var p=typeof Symbol!=\"undefined\"&&Symbol.iterator&&x[Symbol.iterator];if(p)r=p.call(x);else if(typeof x.length==\"number\")r={next:function(){return{done:!0}}};else throw Error(String(x)+\" is not an iterable or ArrayLike\");var u=r,a=u.next().value,b=u.next().value; return [a,b]}";

const JUMP_TO_END: &str = "z.prototype.jumpToEnd=z.prototype.U;";

fn options(unsafe_transforms: bool) -> Options {
    Options {
        unsafe_transforms,
        unpack: false,
        jsx: false,
        ..Options::default()
    }
}

fn unsafe_options() -> Options {
    options(true)
}

fn transformed(unsafe_transforms: bool, text: &str) -> String {
    Pipeline::new(options(unsafe_transforms))
        .run(text)
        .code()
        .to_string()
}

fn program(body: &str) -> String {
    format!("{RUNTIME}\n{body}\n")
}

fn runs_like_node_in(lanes: &[bool], programs: &[(&str, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs: Vec<(String, String)> = programs
        .iter()
        .map(|(label, text)| (label.to_string(), text.clone()))
        .collect();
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

fn named_holders() -> Vec<(&'static str, String)> {
    [
        ("function holder", "function f(){var u=function(){},n=u.name;return n}console.log(JSON.stringify(f()));"),
        ("arrow holder", "function f(){var u=()=>0,n=u.name;return n}console.log(JSON.stringify(f()));"),
        ("class holder", "function f(){var u=class{},n=u.name;return n}console.log(JSON.stringify(f()));"),
        ("constructor name", "function f(){var u=function(){},c=u.prototype,n=c.constructor.name;return n}console.log(JSON.stringify(f()));"),
        ("default holder", "function f(s){var {u=function(){}}=s,n=u.name;return n}console.log(JSON.stringify(f({})));"),
        ("array default holder", "function f(s){var [u=class{}]=s,n=u.name;return n}console.log(JSON.stringify(f([])));"),
    ]
    .into_iter()
    .map(|(label, body)| (label, program(body)))
    .collect()
}

#[test]
fn an_anonymous_function_holder_keeps_its_name_in_the_default_lane() {
    let programs = named_holders();
    for (label, text) in &programs {
        let code = transformed(false, text);
        assert!(!code.contains("{ name: n } = function"), "{label}: {code}");
        assert!(!code.contains("{ name: n } = class"), "{label}: {code}");
    }
    runs_like_node_in(&[false], &programs);
}

#[test]
fn a_named_holder_still_becomes_a_pattern_in_the_default_lane() {
    let text =
        program("function f(){var u=function(){},n=u.name,l=u.length;return n+l}console.log(f());");
    let code = transformed(false, &text);
    assert!(code.contains("{ name: n, length: l } = u"), "{code}");
    runs_like_node_in(&[false], &[("named", text)]);
}

fn lifted_parameters() -> Vec<(&'static str, String)> {
    [
        ("typeof parameter", "function f(c){var d;[d]=c;return [d,typeof c].join()}console.log(f([1]));"),
        ("closure over parameter", "function f(c){var d;[d]=c;return function(){return c}}console.log(JSON.stringify(f([1])()));"),
        ("parameter read later", "function f(c){var d,e;[d,e]=c;return d+e+c.length}console.log(f([1,2]));"),
    ]
    .into_iter()
    .map(|(label, body)| (label, program(body)))
    .collect()
}

#[test]
fn a_parameter_the_body_still_reads_is_not_lifted() {
    let programs = lifted_parameters();
    for (label, text) in &programs {
        let code = transformed(true, text);
        assert!(!code.contains("function f([d"), "{label}: {code}");
    }
    runs_like_node_in(&[false, true], &programs);
}

#[test]
fn a_parameter_read_only_by_the_pattern_is_still_lifted() {
    let text = program("function f(c){var d;[d]=c;return d+1}console.log(f([1]));");
    let code = transformed(true, &text);
    assert!(code.contains("function f([d])"), "{code}");
    runs_like_node_in(&[false, true], &[("lifted", text)]);
}

fn dead_zone_keys() -> Vec<(&'static str, String)> {
    [
        ("let key after the reads", "function f(s){var t=s,a=t[k],b=t.b;let k=\"a\";return a+b}try{f(null)}catch(e){console.log(e.name)}try{f({})}catch(e){console.log(e.name)}"),
        ("outer const key", "function f(s){var t=s,a=t[k],b=t.b;return a+b}try{f(null)}catch(e){console.log(e.name)}const k=\"a\";console.log(f({a:1,b:2}));"),
        ("class key", "function f(s){var t=s,a=t[K],b=t.b;class K{}return a+b}try{f(null)}catch(e){console.log(e.name)}"),
    ]
    .into_iter()
    .map(|(label, body)| (label, program(body)))
    .collect()
}

#[test]
fn a_computed_key_that_may_be_in_its_dead_zone_keeps_the_reads() {
    let programs = dead_zone_keys();
    for (label, text) in &programs {
        let code = transformed(true, text);
        assert!(
            !code.contains("[k]: a") && !code.contains("[K]: a"),
            "{label}: {code}"
        );
    }
    runs_like_node_in(&[false, true], &programs);
}

#[test]
fn a_computed_key_declared_earlier_still_becomes_a_pattern() {
    let text = program(
        "function f(s,k){let j=k;var t=s,a=t[j],b=t.b;return a+b}console.log(f({a:1,b:2},\"a\"));try{f(null,\"a\")}catch(e){console.log(e.name)}",
    );
    let code = transformed(true, &text);
    assert!(code.contains("[j]: a"), "{code}");
    runs_like_node_in(&[false, true], &[("earlier let", text)]);
}

fn written_sources() -> Vec<(&'static str, String)> {
    let tail = "\nfunction t(l,x){try{console.log(l,JSON.stringify(f(x)))}catch(e){console.log(l,e.constructor.name,e.message)}}\nt(\"arr\",[1,2,3]);";
    let getter = "var q={get [Symbol.iterator](){WRITE;return function(){return [1,2][Symbol.iterator].call(this)}}};x=q;";
    [
        ("class field", "class K{p=(x=o2)}", "new K()"),
        (
            "class expression field",
            "var K=class{p=(x=o2)};",
            "new K()",
        ),
        (
            "arguments in an arrow",
            "var w=()=>{arguments[0]=o2};",
            "w()",
        ),
    ]
    .into_iter()
    .map(|(label, decl, write)| {
        let body = format!(
            "var o2=[8,9];function f(x){{var r; {decl}{}{SITE}{tail}",
            getter.replace("WRITE", write)
        );
        (label, body)
    })
    .collect()
}

#[test]
fn a_source_written_from_a_class_body_or_arguments_keeps_the_inlined_make_iterator() {
    let programs = written_sources();
    for (label, text) in &programs {
        let code = transformed(true, text);
        assert!(
            code.contains("is not an iterable or ArrayLike"),
            "{label}: {code}"
        );
    }
    runs_like_node_in(&[false, true], &programs);
}

fn fixture_runtime() -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/closure/advanced-es5--generators-1.js");
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    let end = text
        .find("function K(a,b,c)")
        .expect("the fixture's program starts with function K");
    text[..end].to_string()
}

fn aliases_on_the_runtime(runtime: &str, count: usize) -> String {
    let aliases: String = (0..count)
        .map(|i| format!("z.prototype.q{i}=z.prototype.o;"))
        .collect();
    assert!(runtime.contains(JUMP_TO_END));
    let rt = runtime.replacen(JUMP_TO_END, &format!("{JUMP_TO_END}{aliases}"), 1);
    format!("{rt}\nfunction G1(){{return H(G1,function(b){{return b.yield(1,0)}})}}console.log([].concat(l(G1())).join(\",\"));")
}

#[test]
fn many_prototype_aliases_scale_linearly_under_unsafe() {
    let runtime = fixture_runtime();
    assert_scales_linearly(
        "prototype aliases under --unsafe",
        16_000,
        |count| aliases_on_the_runtime(&runtime, count),
        unsafe_options,
    );
}
