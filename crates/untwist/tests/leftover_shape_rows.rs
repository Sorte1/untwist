use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const LANES: [bool; 2] = [false, true];

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

const RUNS_FOLDED: [(&str, &str); 9] = [
    (
        "written-in-a-branch",
        r#"function f(q){let b={};b.kx=1;b.ky="two";const c=b;if(q>1){b=q}return[c.kx,c.ky,typeof b]}console.log(f(1),f(2));"#,
    ),
    (
        "written-in-a-closure",
        r#"function f(q){let b={};b.kx=1;b.ky=2;const c=b;const g=function(){b=q};g();return[c.kx+c.ky,b]}console.log(f(1),f(2));"#,
    ),
    (
        "written-in-a-loop-around-the-run",
        r#"function f(q){const r=[];for(let i=0;i<3;i++){let b={};b.kx=5;r.push(b.kx);if(i===q){b=null}r.push(b)}return JSON.stringify(r)}console.log(f(1),f(9));"#,
    ),
    (
        "var-written-by-the-earlier-turn-of-a-loop",
        r#"function f(q){const r=[];for(let i=0;i<3;i++){var b={};b.kx=1;b.ky=2;r.push(b);if(i===q){b=7}r.push(b)}return JSON.stringify(r)}console.log(f(1),f(2));"#,
    ),
    (
        "written-before-the-run",
        r#"function f(q){b=q;var b={};b.kx=1;b.ky=2;return JSON.stringify(b)}console.log(f(1),f(2));"#,
    ),
    (
        "function-values",
        r#"function f(q){let b={};b.kx=function(a,c){return a+c};b.ky="z";const c=b;if(q>1){b=q}return[c.kx(q,1),c.ky,typeof b]}console.log(f(1),f(2));"#,
    ),
    (
        "written-in-a-nested-function-that-runs-the-outer-one-again",
        r#"function f(q){let b={};b.kx=q;b.ky=2;const c=b;const g=()=>{b=0;return q>0?f(q-1):"end"};return[g(),c.kx,c.ky,b]}console.log(JSON.stringify(f(2)));"#,
    ),
    (
        "written-with-an-update",
        r#"function f(q){let b={};b.kx=1;b.ky=2;const c=b;if(q>1){b++}return[c.kx,String(b)]}console.log(f(1),f(2));"#,
    ),
    (
        "top-level-let",
        r#"let b={};b.kx=1;b.ky=2;const c=b;if(process.argv.length>90){b=1}console.log(c.kx,c.ky,typeof b,c);"#,
    ),
];

const RUNS_KEPT: [(&str, &str, &str); 12] = [
    (
        "value-calls-a-writer",
        "b.kx = g()",
        r#"function f(q){let b={};b.kx=g();b.ky=2;function g(){const o=b;b={own:q};return o===b}return JSON.stringify(b)}console.log(f(1),f(2));"#,
    ),
    (
        "value-reads-a-getter-that-writes",
        "b.kx = o.v",
        r#"function f(q){const o={get v(){b={own:q};return 1}};let b={};b.kx=o.v;b.ky=2;return JSON.stringify(b)}console.log(f(1),f(2));"#,
    ),
    (
        "value-converts-an-object-that-writes",
        "b.kx = ",
        r#"function f(q){const o={valueOf(){b={own:q};return 1}};let b={};b.kx=o+1;b.ky=2;return JSON.stringify(b)}console.log(f(1),f(2));"#,
    ),
    (
        "key-converts-an-object-that-writes",
        "b[o] = 1",
        r#"function f(q){const o={toString(){b={own:q};return "k"}};let b={};b[o]=1;b.ky=2;return JSON.stringify(b)}console.log(f(1),f(2));"#,
    ),
    (
        "value-read-before-its-declaration",
        "b.kx = late",
        r#"function f(q){let b={};const see=()=>JSON.stringify(b);try{b.ky=2;b.kx=late;let late=1}catch(e){if(q>1){b=q}return see()+e.name}}console.log(f(1),f(2));"#,
    ),
    (
        "alias-between",
        "b.kx = 1",
        r#"function f(q){let b={};const c=b;console.log(Object.keys(c).length);b.kx=1;if(q>1){b=q}return JSON.stringify([b,c])}console.log(f(1),f(2));"#,
    ),
    (
        "read-between",
        "b.ky = 2",
        r#"function f(q){let b={};b.kx=1;console.log(JSON.stringify(b));b.ky=2;if(q>1){b=q}return JSON.stringify(b)}console.log(f(1),f(2));"#,
    ),
    (
        "written-between",
        "b.kx = 1",
        r#"function f(q){let b={};b={own:q};b.kx=1;b.ky=2;return JSON.stringify(b)}console.log(f(1),f(2));"#,
    ),
    (
        "proto-key",
        "b.__proto__ = ",
        r#"function f(q){let b={};b.__proto__=null;b.kx=1;const c=b;if(q>1){b=q}return[Object.getPrototypeOf(c),typeof b]}console.log(f(1),f(2));"#,
    ),
    (
        "key-of-a-frozen-object-prototype",
        "b.toString = 1",
        r#"Object.freeze(Object.prototype);function f(q){let b={};b.toString=1;b.kx=1;const c=b;if(q>1){b=q}return[Object.keys(c).join(),typeof b]}console.log(f(1),f(2));"#,
    ),
    (
        "later-key-of-a-frozen-object-prototype",
        "b.valueOf = 8",
        r#"Object.freeze(Object.prototype);function f(q){let b={};b.kx=2;b.valueOf=8;const c=b;if(q>1){b=q}return[Object.keys(c).join(),typeof b]}console.log(f(1),f(2));"#,
    ),
    (
        "top-level-var-of-a-script",
        "name.kx = 1",
        r#"Object.defineProperty(globalThis,"zz",{value:1});var name={};name.kx=1;name.ky=2;if(name.kx){name=3}console.log(typeof name);"#,
    ),
];

const PATCHED_PROTOTYPES: [(&str, &str); 8] = [
    (
        "setter-on-object-prototype",
        r#"Object.defineProperty(Object.prototype,"kx",{set(v){console.log("set",v)},configurable:true});function f(q){let b={};b.kx=1;b.ky=2;const c=b;if(q>1){b=q}return[JSON.stringify(c),c.kx,typeof b]}console.log(f(1),f(2));"#,
    ),
    (
        "setters-on-object-prototype",
        r#"Object.defineProperties(Object.prototype,{kx:{set(v){console.log("set",v)},configurable:true}});function f(q){let b={};b.kx=1;b.ky=2;const c=b;if(q>1){b=q}return[JSON.stringify(c),c.kx,typeof b]}console.log(f(1),f(2));"#,
    ),
    (
        "old-setter-on-object-prototype",
        r#"Object.prototype.__defineSetter__("kx",function(v){console.log("set",v)});function f(q){let b={};b.kx=1;b.ky=2;const c=b;if(q>1){b=q}return[JSON.stringify(c),c.kx,typeof b]}console.log(f(1),f(2));"#,
    ),
    (
        "old-getter-on-object-prototype",
        r#"Object.prototype.__defineGetter__("kx",function(){return 7});function f(q){let b={};b.kx=1;b.ky=2;const c=b;if(q>1){b=q}return[JSON.stringify(c),c.kx,typeof b]}console.log(f(1),f(2));"#,
    ),
    (
        "setter-from-a-code-text",
        r#"(0,eval)('Object.defineProperty(Object.prototype,"kx",{set(v){console.log("set",v)},configurable:true})');function f(q){let b={};b.kx=1;b.ky=2;const c=b;if(q>1){b=q}return[JSON.stringify(c),c.kx,typeof b]}console.log(f(1),f(2));"#,
    ),
    (
        "setter-by-a-name-built-at-run-time",
        r#"var nm=Object.getOwnPropertyNames(Object).filter(function(n){return n.length===14&&n[0]==="d"})[0];Object[nm](Object.prototype,"kx",{set(v){console.log("set",v)},configurable:true});function f(q){let b={};b.kx=1;b.ky=2;const c=b;if(q>1){b=q}return[JSON.stringify(c),c.kx,typeof b]}console.log(f(1),f(2));"#,
    ),
    (
        "key-the-program-froze-on-object-prototype",
        r#"Object.prototype.kx=5;Object.freeze(Object.prototype);function f(q){let b={};b.kx=1;b.ky=2;const c=b;if(q>1){b=q}return[JSON.stringify(c),c.kx,typeof b]}console.log(f(1),f(2));"#,
    ),
    (
        "setter-that-replaces-the-object",
        r#"var nm=Object.getOwnPropertyNames(Object).filter(function(n){return n.length===14&&n[0]==="d"})[0];function f(q){Object[nm](Object.prototype,"kx",{set(v){b={own:v}},configurable:true});let b={};b.kx=1;b.ky=2;return JSON.stringify(b)}console.log(f(1),f(2));"#,
    ),
];

const ARRAY: &str = r#"function arr(){const e=["log","one","two","three","four","five"];arr=function(){return e};return arr()}function dec(i,k){i=i-0;const a=arr();let r=a[i];return r}"#;

const WRAPPERS_FOLDED: [(&str, &str); 4] = [
    (
        "unused-vars-before-the-return",
        r#"function w(a,b){var D;var H;return dec(b- -2,a)}console[w(9,-2)](w(9,-1),w(8,0));"#,
    ),
    (
        "unused-vars-before-a-block",
        r#"function w(a,b){var D;var H;{return dec(b- -2,a)}}console[w(9,-2)](w(9,-1),w(8,0));"#,
    ),
    (
        "unused-vars-inside-a-block",
        r#"function w(a,b){{var D,H;{var J;return dec(b- -2,a)}}}console[w(9,-2)](w(9,-1),w(8,0));"#,
    ),
    (
        "never-called",
        r#"function v(){function w(a,b){var D;return dec(b- -2,a)}return dec(4)}console.log(v());console.log(dec(1),dec(2),dec(3));"#,
    ),
];

const WRAPPERS_KEPT: [(&str, &str, &str); 9] = [
    (
        "var-with-a-value",
        "n++",
        r#"let n=0;function w(a,b){var D=n++;return dec(b- -2,a)}console.log(w(9,-1),w(8,0),n);"#,
    ),
    (
        "var-read-in-the-return",
        "var D",
        r#"function w(a,b){var D;return dec(b- -2,D)+typeof D}console.log(w(9,-1),w(8,0));"#,
    ),
    (
        "var-hides-an-outer-name",
        "var D",
        r#"const D=1;function w(a,b){var D;return dec(b- -2,a)+D}console.log(w(9,-1),w(8,0),D);"#,
    ),
    (
        "var-read-by-a-nested-function",
        "var D",
        r#"const D=1;function w(a,b){var D;return function(){return dec(b- -2,a)+D}}console.log(w(9,-1)(),w(8,0)(),D);"#,
    ),
    (
        "var-named-like-a-parameter",
        "var a",
        r#"function w(a,b){var a;return dec(b- -2,a)+a}console.log(w(9,-1),w(8,0));"#,
    ),
    (
        "let",
        "let D",
        r#"function w(a,b){let D;return dec(b- -2,a)+typeof D}console.log(w(9,-1),w(8,0));"#,
    ),
    (
        "eval-in-the-return",
        "var D",
        r#"const D=1;function w(a,b){var D;return dec(b- -2,a)+eval("typeof D")}console.log(w(9,-1),w(8,0),D);"#,
    ),
    (
        "statement-before-the-return",
        "n++",
        r#"let n=0;function w(a,b){var D;n++;return dec(b- -2,a)}console.log(w(9,-1),w(8,0),n);"#,
    ),
    (
        "function-in-the-body",
        "function D",
        r#"function w(a,b){var D;function D(){return 5}return dec(b- -2,a)+D()}console.log(w(9,-1),w(8,0));"#,
    ),
];

fn with_array(source: &str) -> String {
    format!("{ARRAY}{source}")
}

fn wrong_rows(programs: Vec<(&str, String)>) -> Vec<String> {
    let Some(node) = node_or_skip() else {
        return Vec::new();
    };
    let rows: Vec<_> = programs
        .into_iter()
        .map(|(label, source)| (label.to_string(), source))
        .collect();
    let default_lane = |source: &str| lane(source, false);
    let unsafe_lane = |source: &str| lane(source, true);
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    node_rows::mismatches(&node, &rows, &runs)
}

fn in_both_lanes<'r>(
    rows: impl Iterator<Item = (&'r str, String)>,
    is_wrong: impl Fn(&str, &str) -> bool,
) -> Vec<String> {
    rows.flat_map(|(label, source)| LANES.map(|lanes| (label, lanes, lane(&source, lanes))))
        .filter(|(label, _, code)| is_wrong(label, code))
        .map(|(label, lanes, code)| format!("{label} unsafe={lanes}\n{code}"))
        .collect()
}

fn holds_the_run(code: &str) -> bool {
    code.contains("b.kx =") || code.contains("b.ky =")
}

#[test]
fn the_unsafe_lane_folds_a_run_although_the_name_is_written_elsewhere() {
    let left: Vec<_> = RUNS_FOLDED
        .iter()
        .map(|(label, source)| (label, lane(source, true)))
        .filter(|(_, code)| holds_the_run(code))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn the_default_lane_keeps_a_run_when_the_name_is_written_elsewhere() {
    let folded: Vec<_> = RUNS_FOLDED
        .iter()
        .chain(&PATCHED_PROTOTYPES)
        .map(|(label, source)| (label, lane(source, false)))
        .filter(|(_, code)| !holds_the_run(code))
        .collect();
    assert!(folded.is_empty(), "{folded:?}");
}

#[test]
fn the_default_lane_keeps_what_a_patched_prototype_does_to_a_run() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows = PATCHED_PROTOTYPES.map(|(label, source)| (label.to_string(), source.to_string()));
    let default_lane = |source: &str| lane(source, false);
    let runs: [Mode<'_>; 1] = [("default", &default_lane)];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_run_something_could_see_or_change_stays() {
    let rows = RUNS_KEPT.map(|(label, _, source)| (label, source.to_string()));
    let folded = in_both_lanes(rows.into_iter(), |label, code| {
        !RUNS_KEPT
            .iter()
            .any(|(name, kept, _)| *name == label && code.contains(kept))
    });
    assert!(folded.is_empty(), "{}", folded.join("\n"));
}

#[test]
fn folding_a_run_keeps_what_the_program_prints() {
    let folded = RUNS_FOLDED.map(|(label, source)| (label, source.to_string()));
    let kept = RUNS_KEPT.map(|(label, _, source)| (label, source.to_string()));
    let wrong = wrong_rows(folded.into_iter().chain(kept).collect());
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_wrapper_with_unused_empty_vars_is_resolved() {
    let rows = WRAPPERS_FOLDED.map(|(label, source)| (label, with_array(source)));
    let left = in_both_lanes(rows.into_iter(), |_, code| code.contains("dec("));
    assert!(left.is_empty(), "{}", left.join("\n"));
}

#[test]
fn a_wrapper_whose_other_statements_matter_stays() {
    let rows = WRAPPERS_KEPT.map(|(label, _, source)| (label, with_array(source)));
    let folded = in_both_lanes(rows.into_iter(), |label, code| {
        !WRAPPERS_KEPT
            .iter()
            .any(|(name, kept, _)| *name == label && code.contains(kept))
    });
    assert!(folded.is_empty(), "{}", folded.join("\n"));
}

#[test]
fn resolving_a_wrapper_keeps_what_the_program_prints() {
    let folded = WRAPPERS_FOLDED.map(|(label, source)| (label, with_array(source)));
    let kept = WRAPPERS_KEPT.map(|(label, _, source)| (label, with_array(source)));
    let wrong = wrong_rows(folded.into_iter().chain(kept).collect());
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
