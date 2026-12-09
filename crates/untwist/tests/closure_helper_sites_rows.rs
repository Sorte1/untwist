use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const NAMESPACE: &str = "var $jscomp=$jscomp||{};$jscomp.scope={};";
const TEMPLATES: &str = "$jscomp.createTemplateTagFirstArg=function(a){return $jscomp.createTemplateTagFirstArgWithRaw(a,a)};$jscomp.createTemplateTagFirstArgWithRaw=function(a,b){a.raw=b;Object.freeze&&(Object.freeze(a),Object.freeze(b));return a};";
const REST: &str = "$jscomp.getRestArguments=function(){for(var a=Number(this),b=[],c=a;c<arguments.length;c++)b[c-a]=arguments[c];return b};";
const ITERATORS: &str = "$jscomp.arrayIteratorImpl=function(c){var d=0;return function(){return d<c.length?{done:!1,value:c[d++]}:{done:!0}}};$jscomp.arrayIterator=function(c){return{next:$jscomp.arrayIteratorImpl(c)}};$jscomp.makeIterator=function(c){var d=typeof Symbol!=\"undefined\"&&Symbol.iterator&&c[Symbol.iterator];if(d)return d.call(c);if(typeof c.length==\"number\")return $jscomp.arrayIterator(c);throw Error(String(c)+\" is not an iterable or ArrayLike\");};$jscomp.arrayFromIterator=function(c){for(var d,e=[];!(d=c.next()).done;)e.push(d.value);return e};$jscomp.arrayFromIterable=function(c){return c instanceof Array?c:$jscomp.arrayFromIterator($jscomp.makeIterator(c))};";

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

fn runs_like_node(programs: &[(&str, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs: Vec<(String, String)> = programs
        .iter()
        .map(|(label, text)| (label.to_string(), text.clone()))
        .collect();
    let run_safe = |text: &str| transformed(false, text);
    let run_unsafe = |text: &str| transformed(true, text);
    let modes: [Mode<'_>; 2] = [("default", &run_safe), ("unsafe", &run_unsafe)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const REST_USE: &str =
    "function f(a){var r=$jscomp.getRestArguments.apply(1,arguments);return a+\":\"+r.join(\",\")}";

#[test]
fn a_rest_helper_defined_after_template_objects_is_still_used() {
    let text = format!(
        "{NAMESPACE}{TEMPLATES}var T=$jscomp.createTemplateTagFirstArg([\"a\",\"b\"]);{REST}\n{REST_USE}\nconsole.log(f(1,2,3));\n"
    );
    for lane in [false, true] {
        let code = transformed(lane, &text);
        assert!(code.contains("function f(a, ...r)"), "{code}");
    }
    let fixture_code = transformed(true, &fixture("simple-es5--template-literals-1.js"));
    assert!(
        fixture_code.contains("function tag(a, ...b)"),
        "{fixture_code}"
    );
    assert!(!fixture_code.contains("getRestArguments"), "{fixture_code}");
    runs_like_node(&[("late rest", text)]);
}

#[test]
fn a_rest_helper_defined_after_code_that_runs_keeps_its_call() {
    let programs = [
        (
            "call before the helper",
            format!("{NAMESPACE}{TEMPLATES}var T=$jscomp.createTemplateTagFirstArg([\"a\",\"b\"]);try{{console.log(f(1,2))}}catch(e){{console.log(e instanceof TypeError)}}{REST}\n{REST_USE}\nconsole.log(f(1,2,3));\n"),
        ),
        (
            "template object of a variable",
            format!("{NAMESPACE}{TEMPLATES}var s=String(1),T=$jscomp.createTemplateTagFirstArg([s,\"b\"]);{REST}\n{REST_USE}\nconsole.log(f(1,2,3),T.raw.length);\n"),
        ),
    ];
    for (label, text) in &programs {
        for lane in [false, true] {
            let code = transformed(lane, text);
            assert!(code.contains("getRestArguments.apply"), "{label}: {code}");
        }
    }
    runs_like_node(&programs);
}

#[test]
fn a_spread_call_argument_becomes_an_array_spread_under_unsafe() {
    let text = format!(
        "{NAMESPACE}{ITERATORS}\nfunction sum(){{for(var t=0,i=0;i<arguments.length;i++)t+=arguments[i];return t}}var o={{vals:new Set([7,8]),total:function(){{return sum.apply(null,(0,$jscomp.arrayFromIterable)(this.vals))}}}};console.log(o.total());\n"
    );
    let code = transformed(true, &text);
    assert!(code.contains("sum.apply(null, [...this.vals])"), "{code}");
    assert!(!code.contains("arrayFromIterable"), "{code}");
    let fixture_code = transformed(true, &fixture("simple-es5--spread-1.js"));
    assert!(!fixture_code.contains("$jscomp"), "{fixture_code}");
    runs_like_node(&[("apply spread", text)]);
}

#[test]
fn an_iterable_helper_outside_a_two_argument_apply_is_kept() {
    let programs = [
        (
            "three arguments",
            format!("{NAMESPACE}{ITERATORS}\nfunction g(){{return arguments.length}}console.log(g.apply(null,(0,$jscomp.arrayFromIterable)([1,2]),3));\n"),
        ),
        (
            "kept identity",
            format!("{NAMESPACE}{ITERATORS}\nvar a=[1,2];var b=(0,$jscomp.arrayFromIterable)(a);console.log(a===b);\n"),
        ),
    ];
    for (label, text) in &programs {
        let code = transformed(true, text);
        assert!(code.contains("arrayFromIterable"), "{label}: {code}");
    }
    runs_like_node(&programs);
}
