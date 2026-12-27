use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{mismatches, node_or_skip};

const DECODER: &str = r#"
function L(a){a=a-0;const g=A();return g[a];}
function A(){const u=["hello","world","aaaaa","push"];A=function(){return u;};return A();}
"#;

const ROWS: [(&str, &str); 6] = [
    (
        "a key object",
        r#"function h(b){var r=[];r.push(k(b));const d={a3:function(a,b){return a!==b}};x:function k(c){try{return d.a3(c,1)}catch(e){return e.name}}r.push(k(b));return r.join("|")}console.log(h(1),h(2));"#,
    ),
    (
        "a var under two labels",
        r#"function h(b){var r=[];r.push(k(b));var d={abcde:function(a,b){return a!==b},fghij:"same"};x:y:function k(c){try{return d.abcde(c,1)+d.fghij}catch(e){return e.name}}r.push(k(b));return r.join("|")}console.log(h(1),h(2));"#,
    ),
    (
        "in a block",
        r#"function h(b){var r=[];{r.push(k(b));const d={a3:function(a,b){return a!==b}};x:function k(c){try{return d.a3(c,1)}catch(e){return e.name}}r.push(k(b));}return r.join("|")}console.log(h(1),h(2));"#,
    ),
    (
        "in a switch case",
        r#"function h(b){var r=[];switch(b){case 1:r.push(k(b));case 2:const d={a3:function(a,b){return a!==b}};x:function k(c){try{return d.a3(c,1)}catch(e){return e.name}}r.push(k(b));}return r.join("|")}console.log(h(1),h(2));"#,
    ),
    (
        "an array",
        r#"function h(b){var r=[];r.push(k(b));const s=["one","two"];x:function k(c){try{return s[1]}catch(e){return e.name}}r.push(k(b));return r.join("|")}console.log(h(1),h(2));"#,
    ),
    (
        "a decoder alias",
        r#"function h(b){var r=[];r.push(k(b));const Z=L;x:function k(c){try{return Z(1)}catch(e){return e.name}}r.push(k(b));return r.join("|")}console.log(h(1),h(2));"#,
    ),
];

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

#[test]
fn a_labelled_function_can_be_called_before_the_declaration_it_reads() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs: Vec<_> = ROWS
        .iter()
        .map(|(label, source)| (label.to_string(), format!("{source}{DECODER}")))
        .collect();
    let default = |source: &str| lane(source, false);
    let unsafe_lane = |source: &str| lane(source, true);
    let modes: [(&str, &dyn Fn(&str) -> String); 2] =
        [("default", &default), ("unsafe", &unsafe_lane)];
    assert_eq!(mismatches(&node, &programs, &modes), Vec::<String>::new());
}

const EXPORTED: [(&str, &str); 3] = [
    (
        "export function",
        r#"const r=[];r.push(k(1));const s=["one","two"];export function k(c){try{return s[1]}catch(e){return e.name}}r.push(k(1));console.log(r.join("|"));"#,
    ),
    (
        "export default function",
        r#"const r=[];r.push(k(1));const s=["one","two"];export default function k(c){try{return s[1]}catch(e){return e.name}}r.push(k(1));console.log(r.join("|"));"#,
    ),
    (
        "called through another export",
        r#"const r=[];r.push(m());const s=["one","two"];export function k(c){try{return s[1]}catch(e){return e.name}}export function m(){return k(1)}console.log(r.join("|"));"#,
    ),
];

#[test]
fn an_exported_function_can_be_called_before_the_declaration_it_reads() {
    for unsafe_transforms in [false, true] {
        let folded: Vec<_> = EXPORTED
            .iter()
            .map(|(label, source)| (label, lane(source, unsafe_transforms)))
            .filter(|(_, out)| !out.contains("s[1]"))
            .collect();
        assert!(folded.is_empty(), "{folded:#?}");
    }
}
