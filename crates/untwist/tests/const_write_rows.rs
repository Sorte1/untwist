use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{node_or_skip, script_mismatches};

const DECODER: &str = r#"
function L(a){a=a-0;const g=A();return g[a];}
function A(){const u=["hello","world","aaaaa","push"];A=function(){return u;};return A();}
"#;

const WRITES: [&str; 26] = [
    "v=9",
    "v=v",
    "v=null",
    "(1,v=9)",
    "r.push(typeof(v=9))",
    "v+=1",
    "v-=1",
    "v||=0",
    "v&&=0",
    "v??=0",
    "v++",
    "--v",
    "[v]=[9]",
    "[v=1]=[]",
    "[...v]=[9]",
    "({v}={v:9})",
    "({z:v=1}={})",
    "({...v}={a:9})",
    "[{z:[v]}]=[{z:[9]}]",
    "for(v in{q:1});",
    "for(v of[9]);",
    "for([v]of[[9]]);",
    "for(v=0;false;);",
    "(()=>{v=9})()",
    "(function(){v=9})()",
    "if(n==2){v=9}",
];

const OBJECTS: [(&str, &str); 8] = [
    ("const v={a:1};", "v.a"),
    ("const v={a:\"zz\"};", "v[\"a\"]"),
    ("const v={a:1,b:\"x\"};", "v.a+v.b"),
    ("const v={};v.a=1;", "v.a"),
    ("const v={};v.a=1;v.b=\"s\";", "JSON.stringify(v)"),
    ("const v={q:1,z:2};", "JSON.stringify({k:v})"),
    ("const v={a:1};", "JSON.stringify({...v,b:2})"),
    ("const v={f:function(a,b){return a+b}};", "v.f(1,n)"),
];

const DECODER_ARGUMENTS: [(&str, &str); 6] = [
    ("const v=1;", "L(v)"),
    ("const v=\"0x1\";", "L(v)"),
    ("const v=1,q=2;", "L(v)+L(q)"),
    ("const v=1;let q;q=v;", "L(q)"),
    ("const v={k:1};", "L(v.k)"),
    ("const v={k:1,j:2};", "L(v.k)+L(v.j)"),
];

const TWO_CALLS: &str =
    "for(var t=1;t<3;t++){try{console.log(h(t))}catch(e){console.log(\"!\"+e.name)}}";

fn caught(write: &str) -> String {
    format!("try{{{write}}}catch(e){{r.push(e.name)}}")
}

fn placements(declared: &str, used: &str, write: &str) -> Vec<String> {
    let caught = caught(write);
    let used = format!("r.push({used});");
    vec![
        format!("{declared}{caught}{used}"),
        format!("{declared}{used}{caught}"),
        format!("{declared}{used}{write};r.push(\"no\");"),
        format!("{declared}{write};{used}"),
        format!("{declared}if(n>50){{{write}}}{used}"),
        format!("{caught}{declared}{used}"),
        format!(
            "function z(){{{write}}}{declared}{}{used}",
            caught.replace(write, "z()")
        ),
    ]
}

fn inside_a_function(body: &str) -> String {
    format!("function h(n){{var r=[];{body}return r.join(\"|\")}}{TWO_CALLS}")
}

fn at_the_top(body: &str) -> String {
    format!("var n=1,r=[];{body}console.log(r.join(\"|\"));")
}

fn rows(shapes: &[(&str, &str)], machinery: &str) -> Vec<Vec<String>> {
    shapes
        .iter()
        .flat_map(|(declared, used)| {
            WRITES
                .iter()
                .flat_map(move |write| placements(declared, used, write))
        })
        .flat_map(|body| {
            [
                inside_a_function(&body),
                format!("\"use strict\";{}", at_the_top(&body)),
            ]
        })
        .map(|source| vec![source + machinery])
        .collect()
}

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn assert_kept(rows: &[Vec<String>]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    for unsafe_transforms in [false, true] {
        let wrong = script_mismatches(&node, rows, &|scripts| {
            scripts
                .iter()
                .map(|script| lane(script, unsafe_transforms))
                .collect()
        });
        assert!(
            wrong.is_empty(),
            "unsafe {unsafe_transforms}: {} wrong, first {:#?}",
            wrong.len(),
            wrong.first()
        );
    }
}

fn assert_each_kept(sources: &[&str]) {
    let rows: Vec<Vec<String>> = sources.iter().map(|text| vec![text.to_string()]).collect();
    assert_kept(&rows);
}

#[test]
fn a_write_to_a_const_object_still_throws() {
    assert_kept(&rows(&OBJECTS, ""));
}

#[test]
fn a_write_to_a_const_decoder_argument_still_throws() {
    assert_kept(&rows(&DECODER_ARGUMENTS, DECODER));
}

#[test]
fn a_written_const_decoder_argument_is_still_decoded() {
    let source = inside_a_function("const v=1;r.push(L(v));try{v=9}catch(e){r.push(e.name)}");
    for unsafe_transforms in [false, true] {
        let out = lane(&format!("{source}{DECODER}"), unsafe_transforms);
        assert!(out.contains("\"world\""), "{out}");
        assert!(out.contains("const v = 1;"), "{out}");
    }
}

#[test]
fn an_unwritten_const_object_is_still_inlined() {
    for unsafe_transforms in [false, true] {
        let out = lane(
            &inside_a_function("const v={a:1};r.push(v.a);"),
            unsafe_transforms,
        );
        assert!(!out.contains("const v"), "{out}");
    }
}

const FLATTENED: &str = "function f(n){const o=\"1|0|2\".split(\"|\");let i=0;while(true){switch(o[i++]){\
case\"0\":console.log(\"b\");continue;case\"1\":console.log(\"a\");continue;case\"2\":return n;}break;}}\
try{console.log(f(1))}catch(e){console.log(e.name)}";

#[test]
fn a_flattened_switch_with_a_const_counter_still_throws() {
    let source = FLATTENED.replace("let i", "const i");
    assert_each_kept(&[FLATTENED, &source]);
    assert!(!lane(FLATTENED, false).contains("switch"));
}

const CONSOLE_PROTECTION: &str = include_str!("data/const_write/console_protection.js");

#[test]
fn a_protection_that_writes_its_const_counter_still_throws() {
    let counter = "for (let i = 0;";
    assert!(CONSOLE_PROTECTION.contains(counter));
    let source = CONSOLE_PROTECTION.replace(counter, "for (const i = 0;");
    assert_each_kept(&[&source]);
    for unsafe_transforms in [false, true] {
        assert!(!lane(CONSOLE_PROTECTION, unsafe_transforms).contains("trace"));
    }
}

const DISPATCHER: &str = include_str!("../../../fixtures/js-confuser-decode/lifted-dispatcher.js");

#[test]
fn a_dispatcher_that_writes_its_const_output_still_throws() {
    let output = "let output";
    assert!(DISPATCHER.contains(output));
    let source = DISPATCHER.replace(output, "const output");
    assert_each_kept(&[&source]);
    assert!(!lane(DISPATCHER, false).contains("dispatcher"));
}

const DEAD_BRANCH_WRITE: &str = include_str!("data/const_write/dead_branch_write.js");

#[test]
fn a_const_object_written_only_in_dead_code_is_still_decoded_under_unsafe() {
    let out = lane(DEAD_BRANCH_WRITE, true);
    assert!(out.contains("console.log(\"fruit\""), "{out}");
    assert!(!out.contains("fromCharCode"), "{out}");
}

fn fixture(path: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/../../fixtures/{path}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn each_as_const(source: &str, declaration: &str) -> Vec<String> {
    let constant = declaration.replacen("var", "const", 1);
    source
        .match_indices(declaration)
        .map(|(at, _)| {
            let after = &source[at + declaration.len()..];
            format!("{}{constant}{after}", &source[..at])
        })
        .collect()
}

fn assert_kept_as_const(path: &str, declaration: &str) {
    let programs = each_as_const(&fixture(path), declaration);
    assert!(!programs.is_empty(), "{path} has no {declaration}");
    let programs: Vec<&str> = programs.iter().map(String::as_str).collect();
    assert_each_kept(&programs);
}

#[test]
fn a_lowered_for_of_with_const_flags_still_throws() {
    for path in [
        "untranspile/matrix/swc-1.16/es5/for-of.js",
        "untranspile/matrix/swc-1.16/es5/for-of-exits.js",
        "untranspile/matrix/babel-7.0/ie11/for-of.js",
    ] {
        assert_kept_as_const(path, "var _iteratorNormalCompletion");
    }
}

#[test]
fn a_helper_that_writes_to_its_own_const_still_throws() {
    assert_kept_as_const("untranspile/hand/assign-proto-source.js", "var __assign");
}

#[test]
fn a_decoder_that_writes_to_its_const_before_it_is_set_still_throws() {
    for (path, declaration) in [
        (
            "0.28.5--rc4-norot-shuf-t1-keys--iife--uglify--functions-1.js",
            "var n=c.lezsag",
        ),
        (
            "0.20.4--b64-norot-t1-split--iife--uglify--empty-log-1.js",
            "var r=c[t=+t]",
        ),
    ] {
        assert_kept_as_const(&format!("obfuscator-versions/{path}"), declaration);
    }
}

const POLYFILLED_DECODER: &str = include_str!("data/const_write/polyfilled_decoder.js");

#[test]
fn a_decoder_whose_polyfill_writes_to_a_const_still_throws() {
    let holder = "let x=0;";
    assert!(POLYFILLED_DECODER.contains(holder));
    let source = POLYFILLED_DECODER.replace(holder, "const x=0;");
    assert_each_kept(&[&source]);
}

const OUTER_BINDINGS: [(&str, &str); 9] = [
    ("", ""),
    ("var v;", ""),
    ("var v=0;", ""),
    ("var v=0;", "console.log(v);"),
    ("let v=0;", ""),
    ("function v(){}", ""),
    ("v=0;", ""),
    ("(function(){var v;", "})();"),
    ("(function(v){", "})(5);"),
];

const GUESSED: [(&str, &str); 6] = [
    ("const v={k:1};", "L(v.k)"),
    ("const v={k:1,j:2};", "L(v.k)+L(v.j)"),
    ("function v(a){return L(a)}", "v(1)"),
    ("function v(a,b){return L(b-3)}", "v(9,4)"),
    (
        "const v={\"abcde\":function(a,b){return a(b)}};",
        "v[\"abcde\"](L,1)",
    ),
    (
        "let v={\"abcde\":function(a,b){return a(b)}};",
        "v[\"abcde\"](L,1)",
    ),
];

const BRANCHED: [&str; 8] = [
    "if(n==1){v=2}",
    "if(n==1){v=2;return \"written\"}",
    "if(n==1){v=\"s\"}",
    "if(n==1){v=void 0;return \"written\"}",
    "n==1&&(v=2);",
    "if(n==1){v=n}",
    "if(n==1){v++}",
    "switch(n){case 1:v=2}",
];

fn shadowing_rows() -> Vec<Vec<String>> {
    let mut found = Vec::new();
    for (opened, closed) in OUTER_BINDINGS {
        for (declared, used) in GUESSED {
            for write in BRANCHED {
                let body = format!("{declared}{write}return {used}");
                found.push(vec![format!(
                    "{opened}function h(n){{{body}}}{TWO_CALLS}{closed}{DECODER}"
                )]);
            }
        }
    }
    found
}

#[test]
fn a_branch_write_to_a_name_that_is_also_bound_outside_still_counts() {
    assert_kept(&shadowing_rows());
}

fn with_branch(outer: &str, write: &str) -> String {
    format!(
        "{outer}function h(n){{const v={{k:1}};{write}return L(v.k)}}\
        try{{console.log(h(1))}}catch(e){{console.log(e.name)}}{DECODER}"
    )
}

#[test]
fn the_guess_is_taken_when_the_branch_write_goes_away() {
    let body = "const v={k:1};const w={k:2};if(L(w.k)===\"hello\"){v=3}if(L(v.k)===\"hello\"){w=3}";
    let source = format!("function h(){{{body}return L(3)}}console.log(h());{DECODER}");
    assert_each_kept(&[&source]);
    assert!(lane(&source, false).contains("k: 1"));
    let out = lane(&source, true);
    assert!(out.contains("\"push\""), "{out}");
    assert!(!out.contains("const") && !out.contains("= 3"), "{out}");
}

#[test]
fn the_guess_is_withdrawn_when_the_branch_write_stays() {
    let source = with_branch("", "if(n==1){v=2}");
    assert_each_kept(&[&source]);
    let out = lane(&source, true);
    assert!(out.contains("const v = { k: 1 };"), "{out}");
    assert!(out.contains("v = 2"), "{out}");
}

#[test]
fn the_guess_is_not_taken_when_the_name_is_also_bound_outside() {
    let source = with_branch("var v=0;", "if(n==1){v=2}");
    let out = lane(&source, true);
    assert!(out.contains("const v = { k: 1 };"), "{out}");
    assert!(out.contains("v = 2"), "{out}");
}
