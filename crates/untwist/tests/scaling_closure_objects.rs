mod common;

use common::scaling::assert_scales_linearly;
use untwist::Options;

const RUNTIME: &str = "var $jscomp=$jscomp||{};$jscomp.scope={};$jscomp.arrayIteratorImpl=function(c){var d=0;return function(){return d<c.length?{done:!1,value:c[d++]}:{done:!0}}};$jscomp.arrayIterator=function(c){return{next:$jscomp.arrayIteratorImpl(c)}};$jscomp.makeIterator=function(c){var d=typeof Symbol!=\"undefined\"&&Symbol.iterator&&c[Symbol.iterator];if(d)return d.call(c);if(typeof c.length==\"number\")return $jscomp.arrayIterator(c);throw Error(String(c)+\" is not an iterable or ArrayLike\");};";

fn groups(count: usize) -> String {
    let chain: Vec<String> = (0..count)
        .map(|at| format!("t{at}=s,a{at}=t{at}.a,b{at}=t{at}.b"))
        .collect();
    format!(
        "{RUNTIME}\nfunction f(s){{var {};return a0+b{}}}console.log(f({{a:1,b:2}}));",
        chain.join(","),
        count - 1
    )
}

fn nested(count: usize) -> String {
    let chain: Vec<String> = (1..count)
        .map(|at| format!("a{at}=a{}.a", at - 1))
        .collect();
    format!(
        "{RUNTIME}\nfunction f(s){{var t=s,a0=t.a,{};return a{}}}console.log(f({{}}));",
        chain.join(","),
        count - 1
    )
}

#[test]
fn a_long_chain_of_object_temporaries_folds_in_linear_time() {
    assert_scales_linearly("object temporaries", 2_000, groups, Options::default);
}

#[test]
fn a_long_chain_of_nested_member_reads_folds_in_linear_time() {
    assert_scales_linearly("nested member reads", 2_000, nested, Options::default);
}
