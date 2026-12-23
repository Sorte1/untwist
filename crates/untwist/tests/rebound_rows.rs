use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

const REBOUND: [(&str, &str); 64] = [
    (
        "forin-const.js",
        r#"(()=>{for(var k="note" in{real:1});console.log(k,{note:"FAKE",real:"ok"}[k]);})();"#,
    ),
    (
        "forin-empty.js",
        r#"(()=>{for(var k="note" in{});console.log(k);})();"#,
    ),
    (
        "forin-num.js",
        r#"(()=>{for(var n=5 in{7:1});console.log(n*2);})();"#,
    ),
    (
        "forin-fn.js",
        r#"(()=>{for(var f=function(){return "first"} in{x:1});console.log(typeof f);})();"#,
    ),
    (
        "redecl-of.js",
        r#"(()=>{var k="a";for(var k of["b"]);console.log(k,{a:1,b:2}[k]);})();"#,
    ),
    (
        "redecl-pat.js",
        r#"(()=>{var k="a";var [k]=["b"];console.log(k,{a:1,b:2}[k]);})();"#,
    ),
    (
        "redecl-fn.js",
        r#"(()=>{var f=()=>"a";var {f}={f:()=>"b"};console.log(f());})();"#,
    ),
    (
        "redecl-obj.js",
        r#"(()=>{var o={add:(a,b)=>a+b,s:"x"};var [o]=[{add:(a,b)=>a-b,s:"y"}];console.log(o.add(5,3),o.s);})();"#,
    ),
    (
        "redecl-objof.js",
        r#"(()=>{var o={add:function(a,b){return a+b},s:"x"};for(var o of[{add:(a,b)=>a-b,s:"y"}]);console.log(o.add(5,3),o["s"]);})();"#,
    ),
    (
        "redecl-arr.js",
        r#"(()=>{var a=["x","y"];var [a]=[["p","q"]];console.log(a[0],a[1]);})();"#,
    ),
    (
        "redecl-getter.js",
        r#"(()=>{var a=["x","y"];var g=i=>a[i];var {g}={g:i=>"z"+i};console.log(g(0),g(1));})();"#,
    ),
    (
        "fn-then-pat.js",
        r#"(()=>{function d(i){return["x","y"][i]}var [d]=[i=>"z"+i];console.log(d(0),d(1));})();"#,
    ),
    (
        "fn-then-of.js",
        r#"(()=>{function d(i){return["x","y"][i]}for(var d of[i=>"z"+i]);console.log(d(0),d(1));})();"#,
    ),
    (
        "param-pat.js",
        r#"(()=>{function h(a){var {a}={a:9};return a+1}console.log(h(1),h(2));})();"#,
    ),
    (
        "param-of.js",
        r#"(()=>{const h=function(a){for(var a of[9]);return a+1};console.log(h(1));})();"#,
    ),
    (
        "param-forin.js",
        r#"(()=>{const h=(a,b)=>{for(var a in{z:1});return a+b};console.log(h("p","q"));})();"#,
    ),
    (
        "alias-global.js",
        r#"(()=>{var g=globalThis;var {g}={g:{parseInt:()=>"own"}};console.log(g.parseInt("7"));})();"#,
    ),
    (
        "alias-pow.js",
        r#"(()=>{var M=Math;for(var M of[{pow:()=>"own"}]);console.log(M.pow(2,3));})();"#,
    ),
    (
        "exp-swc.js",
        r#"(()=>{var _e=Math.pow;var [_e]=[()=>"own"];console.log(_e(2,3));})();"#,
    ),
    (
        "default-param.js",
        r#"(()=>{function h(a){if(a===void 0){a=5}for(var a of[a+1]);return a}console.log(h(),h(1));})();"#,
    ),
    (
        "arguments0.js",
        r#"(()=>{function h(a){var a=arguments.length>1&&arguments[1]!==undefined?arguments[1]:3;return a}console.log(h(1),h(1,2));})();"#,
    ),
    (
        "class-low.js",
        r#"(()=>{var C=function(){function C(){this.v=1}C.prototype.m=function(){return "m"};return C}();var [C]=[class{m(){return "own"}}];console.log(new C().m());})();"#,
    ),
    (
        "loopvar.js",
        r#"(()=>{for(var i=0,n=3;i<n;i++){}for(var n of["z"]);console.log(i,n);})();"#,
    ),
    (
        "ternary-const.js",
        r#"(()=>{var d=false;for(var d of[true]);if(d)console.log("yes");else console.log("no");})();"#,
    ),
    (
        "dead-branch.js",
        r#"(()=>{var d=0;var {d}={d:1};console.log(d?"yes":"no");})();"#,
    ),
    (
        "cff-order.js",
        r#"(()=>{var o="1|0".split("|"),i=0;for(var o of[["0","1"]]);while(true){switch(o[i++]){case"0":console.log("zero");continue;case"1":console.log("one");continue}break}})();"#,
    ),
    (
        "switch-state.js",
        r#"(()=>{var s=0;for(var s of[1]);switch(s){case 0:console.log("zero");break;case 1:console.log("one")}})();"#,
    ),
    (
        "spread.js",
        r#"(()=>{var a=[1,2];var {a}={a:[8,9]};console.log(...a,[...a]);})();"#,
    ),
    (
        "proto-reg.js",
        r#"(()=>{function A(){}A.prototype.x=function(){return "x"};var [A]=[class{x(){return "own"}}];console.log(new A().x());})();"#,
    ),
    (
        "jsonparse.js",
        r#"(()=>{var J=JSON;var [J]=[{parse:()=>"own"}];console.log(J.parse("[1]"));})();"#,
    ),
    (
        "fromchar.js",
        r#"(()=>{var S=String;for(var S of[{fromCharCode:()=>"own"}]);console.log(S.fromCharCode(65));})();"#,
    ),
    (
        "storage.js",
        r#"(()=>{var s={};s.a="x";s.f=function(p,q){return p+q};var [s]=[{a:"y",f:(p,q)=>p*q}];console.log(s.a,s.f(3,4));})();"#,
    ),
    (
        "block-fn.js",
        r#"(()=>{var k="note";{function k(){}}console.log(typeof k);})();"#,
    ),
    (
        "catch-var.js",
        r#"(()=>{var e="out";try{throw "in"}catch(e){var e="set"}console.log(e);})();"#,
    ),
    (
        "catch-of.js",
        r#"(()=>{var v="a";try{throw 1}catch(x){var {v}={v:"b"}}console.log(v,v==="a"?"A":"B");})();"#,
    ),
    (
        "oio-alias.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){var _0x3=_0x2;for(var _0x3 of[i=>"own"+i]);console.log(_0x3(1),_0x2(2));})();"#,
    ),
    (
        "oio-alias-pat.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){var _0x3=_0x2;var {_0x3}={_0x3:i=>"own"+i};console.log(_0x3(1),_0x2(2));})();"#,
    ),
    (
        "oio-key.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){var k=1;for(var k of[2]);console.log(_0x2(k));})();"#,
    ),
    (
        "oio-key-forin.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){for(var k=1 in{2:1});console.log(_0x2(k));})();"#,
    ),
    (
        "oio-storage.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){var o={k:1};var {o}={o:{k:2}};console.log(_0x2(o.k));})();"#,
    ),
    (
        "oio-wrapper.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){function w(i){return _0x2(i)}var [w]=[i=>"own"+i];console.log(w(1),_0x2(2));})();"#,
    ),
    (
        "oio-array.js",
        r#"var arr=["log","hello","world"];function d(i){return arr[i-0]}(function(){for(var arr of[["p","q","r"]]);console.log(arr[1],d(1));})();"#,
    ),
    (
        "oio-key-head-string.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){for(var k="1" in{2:1});console.log(_0x2(k));})();"#,
    ),
    (
        "oio-key-head-label.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){a:for(var k=1 in{2:1})continue a;console.log(_0x2(k));})();"#,
    ),
    (
        "oio-key-head-empty.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){for(var k=1 in{});console.log(_0x2(k));})();"#,
    ),
    (
        "block-key.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){var k=1;{function k(){}}console.log(_0x2(k));})();"#,
    ),
    (
        "block-key-tostring.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){var k=1;{function k(){}k.valueOf=()=>2}console.log(_0x2(k));})();"#,
    ),
    (
        "block-key-if.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){var k=1;if(k)function k(){}console.log(_0x2(k));})();"#,
    ),
    (
        "block-key-switch.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){var k=1;switch(1){case 1:function k(){}}console.log(_0x2(k));})();"#,
    ),
    (
        "block-key-string.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){var k="0x1";{function k(){}}console.log(_0x2(k));})();"#,
    ),
    (
        "block-param.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(k){{function k(){}}console.log(_0x2(k));})(1);"#,
    ),
    (
        "block-wrapper.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){var w=function(i){return _0x2(i)};{function w(i){return "own"+i}}console.log(w(1),_0x2(2));})();"#,
    ),
    (
        "block-storage.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){var o={k:1};{function o(){}o.k=2}console.log(_0x2(o.k));})();"#,
    ),
    (
        "block-global.js",
        r#"(()=>{var g=JSON;{function g(){}g.parse=()=>"own"}console.log(g.parse("[1]"),JSON.parse("[1]"));})();"#,
    ),
    (
        "block-const-if.js",
        r#"(()=>{var d=false;{function d(){}}if(d)console.log("yes");else console.log("no");})();"#,
    ),
    (
        "block-num.js",
        r#"(()=>{var n=5;{function n(){}}console.log(typeof n,n===5);})();"#,
    ),
    (
        "block-fn.js",
        r#"(()=>{var f=()=>"a";{function f(){return "b"}}console.log(f());})();"#,
    ),
    (
        "eval-head.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){eval("for(var k=1 in{2:0});console.log(_0x2(k))")})();"#,
    ),
    (
        "eval-head-comment.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){eval("for/*;*/(var k/* ) */=1 in{2:0});console.log(_0x2(k))")})();"#,
    ),
    (
        "eval-head-escaped.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){eval("for\u00a0(var \\u006b=1\u2028in{2:0});console.log(_0x2(k))")})();"#,
    ),
    (
        "eval-head-quoted.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(()=>{eval("for(var k=';' in{2:0});console.log(_0x2(k))")})();"#,
    ),
    (
        "function-head.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}Function("d","for(var k=function(){;} in{2:0});console.log(d(k))")(_0x2);"#,
    ),
    (
        "eval-head-value.js",
        r#"eval("(function(){for(var k=5 in{});console.log(k===5)})();(function(){for(var k=5 in{a:1});console.log(k===5)})()");"#,
    ),
    (
        "template-text-head.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){var t=`for (var i=0;${"for("}`;for(var k=1 in{2:0});console.log(t,_0x2(k))})();"#,
    ),
];

const ALIAS_REPLACED_BY_A_BLOCK_FUNCTION: [(&str, &str); 2] = [
    (
        "block-alias.js",
        r#"function _0x1(){var a=["log","hello","world","x"];_0x1=function(){return a};return _0x1()}function _0x2(i,k){i=i-0;var a=_0x1();return a[i]}(function(){var d=_0x2;{function d(i){return "own"+i}}console.log(d(1),_0x2(2));})();"#,
    ),
    (
        "ref-block-function-over-an-alias.js",
        r#"var a = ["hello", "world", "foo", "bar"]; function dec(i, k) { i = i - 5; return a[i]; } var d = dec; { function d() { return "other"; } } console.log(d(6));"#,
    ),
];

fn wrong_rows(programs: &[(&str, &str)]) -> Vec<String> {
    let Some(node) = node_or_skip() else {
        return Vec::new();
    };
    let rows: Vec<_> = programs
        .iter()
        .map(|(label, source)| (label.to_string(), source.to_string()))
        .collect();
    let default_lane = |source: &str| lane(source, false);
    let unsafe_lane = |source: &str| lane(source, true);
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    node_rows::mismatches(&node, &rows, &runs)
}

#[test]
fn a_binding_changed_without_an_assignment_is_not_read_as_its_first_value() {
    let wrong = wrong_rows(&REBOUND);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_decoder_alias_a_block_function_replaces_is_a_known_gap_of_the_unsafe_lane() {
    if node_or_skip().is_none() {
        return;
    }
    let wrong = wrong_rows(&ALIAS_REPLACED_BY_A_BLOCK_FUNCTION);
    let labels: Vec<_> = wrong
        .iter()
        .filter_map(|row| row.split(':').next())
        .collect();
    assert_eq!(
        labels,
        [
            "block-alias.js (unsafe)",
            "ref-block-function-over-an-alias.js (unsafe)"
        ],
        "{}",
        wrong.join("\n")
    );
}
