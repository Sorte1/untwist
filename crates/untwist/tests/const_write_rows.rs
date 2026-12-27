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
