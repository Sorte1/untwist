use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{node_or_skip, script_mismatches};

const DECODER: &str = r#"
function L(a){a=a-0;const g=A();return g[a];}
function A(){const u=["hello","world","aaaaa","push"];A=function(){return u;};return A();}
"#;

const WRITES: [&str; 26] = [
    "v=n",
    "v=L",
    "v=v",
    "(1,v=n)",
    "r.push(typeof(v=n))",
    "v+=n",
    "v-=1",
    "v||=n",
    "v&&=n",
    "v??=n",
    "v++",
    "--v",
    "[v]=[n]",
    "[v=1]=[]",
    "[...v]=[n]",
    "({v}={v:n})",
    "({z:v}={z:n})",
    "({...v}={v:n})",
    "[{z:[v]}]=[{z:[n]}]",
    "for(v in{a:1})r.push(3)",
    "for(v of[n])r.push(3)",
    "for([v]of[[n]])r.push(3)",
    "for(v=0;0;);",
    "(()=>v=n)()",
    "(function(){v=n})()",
    "if(n==2){v=n}",
];

const LOCAL_ALIASES: [&str; 6] = [
    "const v=L;",
    "const q=1,v=L;",
    "const y=L;const v=y;",
    "const d={f:L};const v=d.f;",
    "let v=L;",
    "var v=L;",
];

const TOP_LEVEL_ALIASES: [&str; 3] = ["const v=L;", "let v=L;", "var v=L;"];

const OWN_NAMES: [&str; 4] = [
    "var K=function v(q){if(q){try{v=n}catch(e){r.push(e.name)}}return typeof v+L(q)};r.push(K(0),K(1));",
    "var K=function v(a,b){try{v=n}catch(e){r.push(e.name)}return L(b- -1)};r.push(K(5,0),K(5,0));",
    "class v{static s(){try{v=n}catch(e){r.push(e.name)}return L(1)}}r.push(v.s(),typeof v);",
    "const K=class v{static s(){try{v=n}catch(e){r.push(e.name)}return typeof v+L(1)}};r.push(K.s(),K.s());",
];

const TWO_CALLS: &str = "for(var t=1;t<3;t++){try{console.log(h(t))}catch(e){console.log(e.name)}}";

fn used_around(write: &str) -> String {
    format!("r.push(v(1));try{{{write}}}catch(e){{r.push(e.name)}}try{{r.push(v(1))}}catch(e){{r.push(e.name)}}r.push(L(0));")
}

fn inside_a_function(body: &str) -> String {
    format!("function h(n){{var r=[];{body}return r.join(\"|\")}}{TWO_CALLS}{DECODER}")
}

fn at_the_top(alias: &str, write: &str) -> String {
    let body = inside_a_function(&used_around(write));
    format!("{alias}{body}")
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

fn assert_kept(sources: impl Iterator<Item = String>) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows: Vec<Vec<String>> = sources
        .flat_map(|source| [format!("\"use strict\";{source}"), source])
        .map(|source| vec![source])
        .collect();
    for unsafe_transforms in [false, true] {
        let wrong = script_mismatches(&node, &rows, &|scripts| {
            scripts
                .iter()
                .map(|script| lane(script, unsafe_transforms))
                .collect()
        });
        assert!(wrong.is_empty(), "unsafe {unsafe_transforms}: {wrong:#?}");
    }
}

#[test]
fn a_write_to_a_local_decoder_alias_never_reaches_the_decoder() {
    assert_kept(LOCAL_ALIASES.iter().flat_map(|alias| {
        WRITES
            .iter()
            .map(move |write| inside_a_function(&format!("{alias}{}", used_around(write))))
    }));
}

#[test]
fn a_write_to_a_top_level_decoder_alias_never_reaches_the_decoder() {
    assert_kept(
        TOP_LEVEL_ALIASES
            .iter()
            .flat_map(|alias| WRITES.iter().map(move |write| at_the_top(alias, write))),
    );
}

#[test]
fn a_write_to_the_own_name_of_a_function_or_class_is_kept() {
    assert_kept(OWN_NAMES.iter().map(|body| inside_a_function(body)));
}

#[test]
fn an_unwritten_const_decoder_alias_is_still_folded() {
    let source = inside_a_function("const v=L;r.push(v(1),v(0));");
    for unsafe_transforms in [false, true] {
        let out = lane(&source, unsafe_transforms);
        assert!(
            out.contains("\"world\"") && out.contains("\"hello\""),
            "{out}"
        );
        assert!(!out.contains("const v"), "{out}");
    }
}

const DEAD_WRITE: &str = include_str!("data/obfuscator_sweep/alias-dead-write.js");
const DEAD_WRITE_ALIAS: &str = "var e = b;\n    if";
const DEAD_WRITE_CALL: &str = "e = b[e(0xc5)](c);";

#[test]
fn a_const_alias_written_only_in_a_dead_branch_is_folded_under_unsafe() {
    assert!(DEAD_WRITE.contains(DEAD_WRITE_ALIAS));
    for kind in ["var", "let", "const"] {
        let alias = DEAD_WRITE_ALIAS.replace("var", kind);
        let out = lane(&DEAD_WRITE.replace(DEAD_WRITE_ALIAS, &alias), true);
        assert!(out.contains("greet(c).toUpperCase() + \"!\""), "{out}");
        assert!(!out.contains("decodeURIComponent"), "{out}");
    }
}

#[test]
fn a_const_alias_assigned_a_plain_name_in_a_dead_branch_is_folded_under_unsafe() {
    let source = DEAD_WRITE
        .replace(DEAD_WRITE_ALIAS, "const e = b;\n    if")
        .replace(DEAD_WRITE_CALL, "e = c;");
    assert!(source.contains("const e = b;") && source.contains("e = c;"));
    let out = lane(&source, true);
    assert!(out.contains("greet(c).toUpperCase() + \"!\""), "{out}");
    assert!(!out.contains("decodeURIComponent"), "{out}");
}

#[test]
fn a_const_alias_written_in_a_live_branch_still_throws_under_unsafe() {
    let live = "    const e = b;\n    if (e(0xc6) !== e(0xc7))";
    let dead = "    var e = b;\n    if (e(0xc6) === e(0xc7))";
    assert!(DEAD_WRITE.contains(dead) && DEAD_WRITE.contains(DEAD_WRITE_CALL));
    let caught = |write: &str| format!("try {{ {write} }} catch (x) {{ console.log(x.name); }}");
    let writes = [
        "e = c;",
        "e = b;",
        "e = e;",
        "e++;",
        "[e] = [c];",
        "for (e of [c]);",
    ];
    assert_kept(writes.iter().map(|write| {
        DEAD_WRITE
            .replace(dead, live)
            .replace(DEAD_WRITE_CALL, &caught(write))
    }));
}
