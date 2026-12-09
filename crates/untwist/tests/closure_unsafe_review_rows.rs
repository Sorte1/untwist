use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

fn fixture(name: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/closure")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn lines(name: &str, count: usize) -> String {
    let mut text = fixture(name)
        .lines()
        .take(count)
        .collect::<Vec<_>>()
        .join("\n");
    text.push('\n');
    text
}

fn runtime(kind: &str) -> String {
    match kind {
        "gen" => lines("simple-es5--generators-1.js", 32),
        "agen" => lines("simple-es5--async-generators-1.js", 66),
        "cls" => {
            let text = fixture("simple-es5--class-extends-1.js");
            text[..text.find("var Animal=function").expect("runtime end")].to_string()
        }
        _ => "var $jscomp=$jscomp||{};$jscomp.scope={};\n".to_string(),
    }
}

fn transformed(text: &str) -> String {
    let options = Options {
        unsafe_transforms: true,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    Pipeline::new(options).run(text).code().to_string()
}

fn runs_like_node(kind: &str, program: &str) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let text = format!("{}{program}", runtime(kind));
    let run_unsafe = |text: &str| transformed(text);
    let modes: [Mode<'_>; 1] = [("unsafe", &run_unsafe)];
    let wrong = node_rows::mismatches(&node, &[(kind.to_string(), text)], &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_getter_that_returns_an_async_generator_wrapper_keeps_it() {
    runs_like_node(
        "agen",
        r#"var o={get items(){return new $jscomp.AsyncGeneratorWrapper(function c(){return $jscomp.generator.createGenerator(c,function(b){if(b.getNextAddressJsc()==1)return b.yield(new $jscomp.AsyncGeneratorWrapper$ActionRecord($jscomp.AsyncGeneratorWrapper$ActionEnum.YIELD_VALUE,1),2);return b.jumpTo(0)})}())}};
var it=o.items;console.log(typeof it.next);it.next().then(function(r){console.log(JSON.stringify(r))});
"#,
    );
}

#[test]
fn a_yielded_promise_keeps_the_async_generator_wrapper() {
    runs_like_node(
        "agen",
        r#"function W(x){return new $jscomp.AsyncGeneratorWrapper(x)}function R(a,b){return new $jscomp.AsyncGeneratorWrapper$ActionRecord(a,b)}var E=$jscomp.AsyncGeneratorWrapper$ActionEnum;
function ag(){return new $jscomp.AsyncGeneratorWrapper(function c(){var e;return $jscomp.generator.createGenerator(c,function(b){switch(b.getNextAddressJsc()){case 1:return b.setCatchFinallyBlocks(2),b.yield(new $jscomp.AsyncGeneratorWrapper$ActionRecord($jscomp.AsyncGeneratorWrapper$ActionEnum.YIELD_VALUE,Promise.reject("R")),4);case 4:return b.yield(new $jscomp.AsyncGeneratorWrapper$ActionRecord($jscomp.AsyncGeneratorWrapper$ActionEnum.YIELD_VALUE,"after"),5);case 5:return b.leaveTryBlock(0);case 2:return e=b.enterCatchBlock(),b.yield(new $jscomp.AsyncGeneratorWrapper$ActionRecord($jscomp.AsyncGeneratorWrapper$ActionEnum.YIELD_VALUE,"caught "+e),0)}})}())}
var it=ag(),out=[];function step(n){if(!n){console.log(out.join(" | "));return}it.next().then(function(r){out.push(JSON.stringify(r));step(n-1)},function(e){out.push("rejected "+e);step(n-1)})}step(4);
"#,
    );
}

#[test]
fn a_returned_promise_keeps_the_async_generator_wrapper() {
    runs_like_node(
        "agen",
        r#"function ag(){return new $jscomp.AsyncGeneratorWrapper(function c(){return $jscomp.generator.createGenerator(c,function(b){if(b.getNextAddressJsc()==1)return b.yield(new $jscomp.AsyncGeneratorWrapper$ActionRecord($jscomp.AsyncGeneratorWrapper$ActionEnum.YIELD_VALUE,1),2);return b.return(Promise.resolve(5))})}())}
var it=ag(),out=[];function step(n){if(!n){console.log(out.join(" | "));return}it.next().then(function(r){out.push(r.done+":"+(r.value instanceof Promise?"promise":r.value));step(n-1)})}step(3);
"#,
    );
}

#[test]
fn an_async_program_behind_a_default_parameter_keeps_its_state_machine() {
    runs_like_node(
        "agen",
        r#"function boom(){throw new Error("param")}
function f(a=boom()){return(0,$jscomp.asyncExecutePromiseGeneratorProgram)(function(b){return b.return(a)})}
try{f().then(function(v){console.log("resolved",v)},function(e){console.log("rejected",e.message)})}catch(e){console.log("sync throw",e.message)}
"#,
    );
}

#[test]
fn a_for_await_lowering_inside_a_loop_is_kept() {
    runs_like_node(
        "agen",
        r#"function src(a){var i=0,o={next:function(){return Promise.resolve(i<a.length?{value:a[i++],done:!1}:{done:!0})}};o[Symbol.asyncIterator]=function(){return this};return o}
function main(srcs){var a,b,c,d,e,f,h,x,pass;return(0,$jscomp.asyncExecutePromiseGeneratorProgram)(function(m){switch(m.getNextAddressJsc()){case 1:a=[],pass=0;case 40:m.setCatchFinallyBlocks(41);m.setCatchFinallyBlocks(2,3),e=(0,$jscomp.makeAsyncIterator)(srcs[pass]);case 5:return c=void 0,m.yield(e.next(),8);case 8:c=m.getYieldResultJsc();if(c.done){m.jumpTo(3);break}h=c.value;a.push(h);if(h=="bad")throw"boom";m.jumpTo(5);break;case 3:m.enterFinallyBlock(41);m.setFinallyBlock(9);if(!c||c.done||!(d=e.return)){m.jumpTo(9);break}return m.yield(d.call(e),9);case 9:m.enterFinallyBlock(41,0,1);if(b)throw b.error;m.leaveFinallyBlock(10,1);break;case 10:m.leaveFinallyBlock(4);break;case 2:f=m.enterCatchBlock();b={error:f};m.jumpTo(3);break;case 4:m.leaveTryBlock(43);break;case 41:x=m.enterCatchBlock();a.push("caught "+x);case 43:pass++;if(pass<2){m.jumpTo(40);break}return m.return(a.join())}})}
main([src(["a","bad"]),src(["c","d"])]).then(function(v){console.log(v)});
function zz(a){return new $jscomp.AsyncGeneratorWrapper(function c(){return $jscomp.generator.createGenerator(c,function(e){return e.jumpTo(0)})}())}
"#,
    );
}

#[test]
fn a_runtime_prototype_patched_through_an_alias_keeps_its_generators() {
    runs_like_node(
        "gen",
        r#"var CP=$jscomp.generator.Context.prototype;CP.yield=function(a,b){this.nextAddress=b;return{value:"patched:"+a}};
function g(){return $jscomp.generator.createGenerator(g,function(b){if(b.getNextAddressJsc()==1)return b.yield(1,2);return b.return(2)})}
var it=g();console.log(JSON.stringify([it.next(),it.next()]));
"#,
    );
}

#[test]
fn a_reassigned_parameter_read_through_arguments_keeps_its_loop() {
    runs_like_node(
        "gen",
        r#"function find(a){a=(0,$jscomp.makeIterator)(a);var b=a.next();try{for(;!b.done;b=a.next()){var c=b.value;if(c>1)return c+":"+typeof arguments[0].next}}finally{$jscomp.iteratorClose(a,b)}return-1}console.log(find([1,2,3]));
"#,
    );
}

#[test]
fn members_written_before_inherits_keep_the_class() {
    runs_like_node(
        "cls",
        r#"function P(a){this.v=a}P.prototype.get=function(){return this.v};var C=function(a){P.call(this,a)};C.prototype.early=function(){return"early"};$jscomp.inherits(C,P);C.prototype.late=function(){return"late"};var c=new C(1);console.log(typeof c.early,typeof c.late,c.get());
"#,
    );
}

#[test]
fn a_rebound_parent_keeps_the_child_class() {
    runs_like_node(
        "cls",
        r#"function P(a){this.v=a}P.prototype.get=function(){return this.v};function Q(a){this.v="Q"+a}var C=function(a){P.call(this,a)};$jscomp.inherits(C,P);C.prototype.get2=function(){return P.prototype.get.call(this)+"!"};console.log((new C(1)).get2());P=Q;console.log((new C(2)).v);
"#,
    );
}

#[test]
fn a_replaced_parent_prototype_keeps_the_child_class() {
    runs_like_node(
        "cls",
        r#"function P(a){this.v=a}P.prototype.get=function(){return this.v};var C=function(a){P.call(this,a)};$jscomp.inherits(C,P);C.prototype.get=function(){return P.prototype.get.call(this)+"!"};C.prototype.r=function(){return Reflect.get(P.prototype,"tag",this)};P.prototype.tag="old";console.log((new C(1)).get(),(new C(1)).r());P.prototype={get:function(){return"replaced"},tag:"new"};console.log((new C(2)).get(),(new C(2)).r());
"#,
    );
}

#[test]
fn this_in_the_super_call_arguments_keeps_the_class() {
    runs_like_node(
        "cls",
        r#"function P(a){this.v=a}P.prototype.get=function(){return this.v};var C=function(a){P.call(this,this.constructor===C?a+1:a)};$jscomp.inherits(C,P);C.prototype.z=function(){return 1};console.log((new C(1)).get());
"#,
    );
}

#[test]
fn a_write_to_an_arguments_element_keeps_the_class() {
    runs_like_node(
        "cls",
        r#"function P(a){this.v=a}P.prototype.get=function(){return this.v};var C=function(a){P.call(this,a)};$jscomp.inherits(C,P);C.prototype.m=function(a){arguments[0]=5;return a};console.log(new C(21).m(1));
"#,
    );
}

#[test]
fn arguments_handed_to_a_function_keep_the_class() {
    runs_like_node(
        "cls",
        r#"function P(a){this.v=a}P.prototype.get=function(){return this.v};function mut(x){x[0]=5}var C=function(a){P.call(this,a)};$jscomp.inherits(C,P);C.prototype.m=function(a){mut(arguments);return a};console.log(new C(21).m(1));
"#,
    );
}

#[test]
fn a_computed_callee_read_keeps_the_class() {
    runs_like_node(
        "cls",
        r#"function P(a){this.v=a}P.prototype.get=function(){return this.v};var C=function(a){P.call(this,a)};$jscomp.inherits(C,P);C.prototype.k=function(a){return typeof arguments["callee"]};console.log(new C(21).k(1));
"#,
    );
}

#[test]
fn an_assignment_to_arguments_keeps_the_class() {
    runs_like_node(
        "cls",
        r#"function P(a){this.v=a}P.prototype.get=function(){return this.v};var C=function(a){P.call(this,a)};$jscomp.inherits(C,P);C.prototype.m=function(){arguments=[1,2,3];return arguments.length};console.log(new C(1).m());
"#,
    );
}

#[test]
fn a_method_over_an_accessor_keeps_the_class() {
    runs_like_node(
        "cls",
        r#"function P(a){this.v=a}P.prototype.get=function(){return this.v};$jscomp.global.Object.defineProperties(P.prototype,{w:{configurable:!0,enumerable:!0,get:function(){return"getter"},set:function(a){this.setw=typeof a}}});var C=function(a){P.call(this,a)};$jscomp.inherits(C,P);$jscomp.global.Object.defineProperties(C.prototype,{u:{configurable:!0,enumerable:!0,get:function(){return 1}}});C.prototype.u=function(){return 2};C.prototype.w=function(){return"method"};var c=new C(1);console.log(typeof c.u,typeof c.w,C.prototype.setw);
"#,
    );
}

#[test]
fn a_named_constructor_expression_keeps_the_class() {
    runs_like_node(
        "cls",
        r#"function P(a){this.v=a}P.prototype.get=function(){return this.v};var C=function Named(a){P.call(this,a)};$jscomp.inherits(C,P);console.log(C.name,(new C(1)).constructor.name);
"#,
    );
}

#[test]
fn a_loop_object_inside_with_is_kept() {
    runs_like_node(
        "min",
        r#"function run(q){var fns=[];for(var L1={i:0};L1.i<3;L1={i:L1.i},L1.i++){with(q){fns.push(function(a){return function(){return a.i}}(L1));fns.push(L1.i)}}return fns.map(function(a){return typeof a=="function"?a():a}).join(",")}
console.log(run({i:"W"}));
"#,
    );
}
