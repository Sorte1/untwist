use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{mismatches, node_or_skip};

const DECODER: &str = r#"
function L(a){a=a-0;const g=A();return g[a];}
function A(){const u=["hello","world","aaaaa","push"];A=function(){return u;};return A();}
"#;

const LEADING_READS: [(&str, &str); 5] = [
    ("an object", "const z={a:1};const J={x:z};"),
    ("an array", "const z=[1];const J=[z,z];"),
    ("a function", "const J={x:late};function late(){return 1;}"),
    ("one statement", "const z={a:1},J={x:z};"),
    ("a plain copy", "const z=[1];const J=z;"),
];

const RUNNING_READS: [(&str, &str); 6] = [
    (
        "a getter of a literal",
        "const z={get a(){return T();}};const J=z.a;",
    ),
    (
        "a spread that calls",
        "const z={get a(){return T();}};const J={...z};",
    ),
    ("a call", "const J=T();"),
    (
        "a conversion",
        "const z={toString(){return T();}};const J=`${z}`;",
    ),
    (
        "a computed key",
        "const z={toString(){return T();}};const J={[z]:1};",
    ),
    (
        "a binding set later",
        "const J=()=>z;const K={x:late()};const z=1;function late(){return T();}",
    ),
];

const TAIL: &str = r#"console.log(Z(0),typeof J);
if(L(2)==="bbbbb"){new L("x");}
function T(o){const M=Z;return M(1);}
console.log(T(1));"#;

fn program(leading: &str) -> String {
    format!("{leading}const Z=L;\n{TAIL}{DECODER}")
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

fn code(source: &str) -> String {
    lane(source, true)
}

fn rows(leading: &[(&str, &str)]) -> Vec<(String, String)> {
    leading
        .iter()
        .map(|(label, statements)| (label.to_string(), program(statements)))
        .collect()
}

fn wrong(programs: &[(String, String)]) -> Vec<String> {
    let Some(node) = node_or_skip() else {
        return Vec::new();
    };
    let default = |source: &str| lane(source, false);
    mismatches(&node, programs, &[("default", &default), ("unsafe", &code)])
}

#[test]
fn a_read_of_a_binding_already_set_does_not_keep_a_later_alias() {
    let left: Vec<_> = rows(&LEADING_READS)
        .into_iter()
        .map(|(label, source)| (label, code(&source)))
        .filter(|(_, output)| output.contains("function A"))
        .collect();
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn a_read_of_a_binding_already_set_prints_like_its_input() {
    assert_eq!(wrong(&rows(&LEADING_READS)), Vec::<String>::new());
}

#[test]
fn a_leading_statement_that_runs_code_keeps_a_later_alias() {
    let folded: Vec<_> = rows(&RUNNING_READS)
        .into_iter()
        .map(|(label, source)| (label, code(&source)))
        .filter(|(_, output)| !output.contains("function A"))
        .collect();
    assert!(folded.is_empty(), "{folded:#?}");
}

#[test]
fn a_leading_statement_that_runs_code_prints_like_its_input() {
    assert_eq!(wrong(&rows(&RUNNING_READS)), Vec::<String>::new());
}
