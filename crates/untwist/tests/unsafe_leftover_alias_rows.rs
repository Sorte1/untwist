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

const FOLDED: [(&str, &str); 7] = [
    (
        "read-in-the-declaring-function",
        r#"function h(b){const d={abcde:function(a,b){return a!==b}};const p=d;if(p.abcde(b,1)){return 1}return 2}console.log(h(1),h(2));"#,
    ),
    (
        "read-in-a-function-value",
        r#"function h(b){const d={abcde:function(a,b){return a!==b}};const p=d;return function(c){return p.abcde(b,c)}}console.log(h(1)(1),h(2)(1));"#,
    ),
    (
        "read-in-a-nested-declaration-called-later",
        r#"function h(b){const d={abcde:function(a,b){return a!==b},fghij:"same"};const p=d;function k(c){if(p.abcde(b,c)){return b}return p.fghij}return k(1)}console.log(h(1),h(2));"#,
    ),
    (
        "nested-declaration-reached-only-after-a-call",
        r#"function h(b){const n=String(b);const d={abcde:function(a,b){return a!==b},fghij:"same"};const p=d;function k(c){if(p.abcde(n,c)){return n}return p.fghij}return k("1")}console.log(h(1),h(2));"#,
    ),
    (
        "lone-short-key-const",
        r#"var h=function(b){const d={a3:function(a,b){return a!==b}};const p=d;if(p.a3(b,1)){return 1}return 2};console.log(h(1),h(2));"#,
    ),
    (
        "lone-short-key-var",
        r#"var h=function(b){var d={a3:function(a,b){return a!==b}};var p=d;if(p.a3(b,1)){return 1}return 2};console.log(h(1),h(2));"#,
    ),
    (
        "lone-hex-key-in-a-declaration",
        r#"function h(b){const d={_0x4bc90e:function(a,b){return a!==b}};const p=d;if(p._0x4bc90e(b,1)){return 1}return 2}console.log(h(1),h(2));"#,
    ),
];

const KEPT: [(&str, &str); 7] = [
    (
        "nested-declaration-called-before-the-alias",
        r#"function h(b){const r=k(b);const d={abcde:function(a,b){return a!==b}};const p=d;function k(c){try{return p.abcde(c,1)}catch(e){return e.message}}return r+k(b)}console.log(h(1),h(2));"#,
    ),
    (
        "nested-declaration-handed-out-before-the-alias",
        r#"function h(b){const r=[b].map(k);const d={abcde:function(a,b){return a!==b}};const p=d;function k(c){try{return p.abcde(c,1)}catch(e){return e.message}}return r+k(b)}console.log(h(1),h(2));"#,
    ),
    (
        "nested-declaration-called-early-through-another",
        r#"function h(b){const r=m(b);const d={abcde:function(a,b){return a!==b}};const p=d;function m(c){return k(c)}function k(c){try{return p.abcde(c,1)}catch(e){return e.message}}return r+k(b)}console.log(h(1),h(2));"#,
    ),
    (
        "nested-declaration-called-early-by-eval",
        r#"function h(b){const r=eval("k(b)");const d={abcde:function(a,b){return a!==b}};const p=d;function k(c){try{return p.abcde(c,1)}catch(e){return e.message}}return r+k(b)}console.log(h(1),h(2));"#,
    ),
    (
        "alias-of-a-lone-key-reassigned",
        r#"var h=function(b){let d={a3:function(a,b){return a!==b}};let p=d;if(b>1){p={a3:function(){return b}}}return p.a3(b,1)};console.log(h(1),h(2));"#,
    ),
    (
        "alias-of-a-lone-key-handed-out",
        r#"var h=function(b){const d={a3:function(a,b){return a!==b}};const p=d;b(p);return p.a3(2,1)};console.log(h(function(o){o.a3=function(){return "own"}}));"#,
    ),
    (
        "alias-of-a-lone-key-replaced-by-a-block-function",
        r#"var h=function(b){var d={a3:function(a,b){return a!==b}};var p=d;{function p(){}}p.a3=p.a3||function(){return "own"};return p.a3(b,1)};console.log(h(1),h(2));"#,
    ),
];

const PLAIN_HELPERS: [(&str, &str); 3] = [
    (
        "bundled-helper-with-a-five-letter-word-key",
        r#"(function(){var helper$1={scale:function(n,k){return n*k}};var helper=helper$1;function twice(n){return helper.scale(n,2)}console.log(twice(4),twice(5));globalThis.twice=twice})();"#,
    ),
    (
        "bundled-helper-with-a-short-word-key",
        r#"(function(){var helper$1={add:function(n,k){return n+k}};var helper=helper$1;function next(n){return helper.add(n,1)}console.log(next(4),next(5));globalThis.next=next})();"#,
    ),
    (
        "bundled-helper-with-two-word-keys",
        r#"(function(){var helper$1={add:function(n,k){return n+k},scale:function(n,k){return n*k}};var helper=helper$1;function next(n){return helper.add(helper.scale(n,2),1)}console.log(next(4),next(5));globalThis.next=next})();"#,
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
fn an_alias_set_before_every_read_folds_into_its_control_flow_object() {
    let left: Vec<_> = FOLDED
        .iter()
        .map(|(label, source)| (label, lane(source, true)))
        .filter(|(_, code)| code.contains("p =") || code.contains("d ="))
        .collect();
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn folding_an_alias_keeps_what_the_program_prints() {
    let wrong = [
        wrong_rows(&FOLDED),
        wrong_rows(&KEPT),
        wrong_rows(&PLAIN_HELPERS),
    ]
    .concat();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_alias_a_function_may_read_too_early_stays() {
    let folded: Vec<_> = KEPT[..4]
        .iter()
        .map(|(label, source)| (label, lane(source, true)))
        .filter(|(_, code)| !code.contains("p = d"))
        .collect();
    assert!(folded.is_empty(), "{folded:#?}");
}

#[test]
fn an_alias_of_a_helper_with_word_keys_stays() {
    let folded: Vec<_> = PLAIN_HELPERS
        .iter()
        .map(|(label, source)| (label, lane(source, true)))
        .filter(|(_, code)| !code.contains("helper = helper$1"))
        .collect();
    assert!(folded.is_empty(), "{folded:#?}");
}
