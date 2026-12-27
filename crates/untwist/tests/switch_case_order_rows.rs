use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{mismatches, node_or_skip};

const DECODER: &str = r#"
function L(a){a=a-0;const g=A();return g[a];}
function A(){const u=["hello","world","aaaaa","push"];A=function(){return u;};return A();}
"#;

const TABLE: &str = r#"
function table() {
  const words = ["alpha", "beta", "gamma", "log", "same", "other", "delta"];
  table = function () { return words; };
  return table();
}
function dec(index, key) {
  index = index - 100;
  const words = table();
  let word = words[index];
  return word;
}
"#;

const KEY_OBJECTS: [(&str, &str); 3] = [
    (
        "a key object, falling through",
        r#"function h(b){var r=[];switch(b){case 1:r.push(k(b));case 2:const d={a3:function(a,b){return a!==b}};function k(c){try{return d.a3(c,1)}catch(e){return e.name+":"+e.message}}r.push(k(b))}return r.join("|")}console.log(h(1),h(2));"#,
    ),
    (
        "a call in a case test",
        r#"function h(b){var r=[];switch(true){case r.push(k(b))>5:break;default:const d={a3:function(a,b){return a!==b}};function k(c){try{return d.a3(c,1)}catch(e){return e.name+":"+e.message}}r.push(k(b))}return r.join("|")}console.log(h(1),h(2));"#,
    ),
    (
        "a var after a break",
        r#"function h(b){var r=[];switch(b){case 1:r.push(k(b));break;default:var d={a3:function(a,b){return a!==b}};function k(c){try{return d.a3(c,1)}catch(e){return e.name+":"+e.message}}r.push(k(b))}return r.join("|")}console.log(h(1),h(2));"#,
    ),
];

const ALIASES: [(&str, &str); 8] = [
    (
        "an alias of a const object",
        r#"function h(b){var r=[];switch(b){case 1:r.push(k(b));case 2:const d={abcde:function(a,b){return a!==b}};const p=d;function k(c){try{return p.abcde(c,1)}catch(e){return e.name+":"+e.message}}r.push(k(b))}return r.join("|")}console.log(h(1),h(2));"#,
    ),
    (
        "an alias of a var object",
        r#"function h(b){var r=[];switch(b){case 1:r.push(k(b));case 2:var d={a3:function(a,b){return a!==b}};var p=d;function k(c){try{return p.a3(c,1)}catch(e){return e.name+":"+e.message}}r.push(k(b))}return r.join("|")}console.log(h(1),h(2));"#,
    ),
    (
        "an alias of a two function object",
        r#"function h(b){var r=[];switch(b){case 1:r.push(k(b));case 2:const d={abcde:function(a,b){return a!==b},fghij:function(a,b){return a!==b}};const p=d;function k(c){try{return p.abcde(c,1)}catch(e){return e.name+":"+e.message}}r.push(k(b))}return r.join("|")}console.log(h(1),h(2));"#,
    ),
    (
        "an alias after a literal",
        r#"function h(b){var r=[];switch(b){case 1:r.push(k(b));case 2:const z=1;const d={abcde:function(a,b){return a!==b},fghij:function(a,b){return a!==b}};const p=d;function k(c){try{return p.abcde(c,1)}catch(e){return e.name+":"+e.message}}r.push(k(b))}return r.join("|")}console.log(h(1),h(2));"#,
    ),
    (
        "an alias of a function and a string",
        r#"function h(b){var r=[];switch(b){case 1:r.push(k(b));case 2:const d={abcde:function(a,b){return a!==b},fghij:"x"};const p=d;function k(c){try{return p.fghij+p.abcde(c,1)}catch(e){return e.name+":"+e.message}}r.push(k(b))}return r.join("|")}console.log(h(1),h(2));"#,
    ),
    (
        "an alias in a default case",
        r#"function h(b){var r=[];switch(b){case 1:r.push(k(b));break;default:const d={a3:function(a,b){return a!==b}};const p=d;function k(c){try{return p.a3(c,1)}catch(e){return e.name+":"+e.message}}r.push(k(b))}return r.join("|")}console.log(h(1),h(2));"#,
    ),
    (
        "the declaring case written first",
        r#"function h(b){var r=[];switch(b){case 2:const d={a3:function(a,b){return a!==b}};const p=d;function k(c){try{return p.a3(c,1)}catch(e){return e.name+":"+e.message}}r.push(k(b));break;case 1:r.push(k(b))}return r.join("|")}console.log(h(1),h(2));"#,
    ),
    (
        "an alias of a one function object",
        r#"function h(b){var r=[];switch(b){case 1:r.push(k(b));case 2:const d={a3:function(a,b){return a!==b}};const p=d;function k(c){try{return p.a3(c,1)}catch(e){return e.name+":"+e.message}}r.push(k(b))}return r.join("|")}console.log(h(1),h(2));"#,
    ),
];

const DECODER_ALIASES: [(&str, &str); 3] = [
    (
        "a decoder alias",
        r#"function h(b){var r=[];switch(b){case 1:r.push(T(1));break;default: const Z=L;function T(o){try{const M=Z;return M(1)}catch(e){return e.name+":"+e.message}}r.push(T(1),typeof J)}return r.join("|")}console.log(h(1),h(2));"#,
    ),
    (
        "a decoder alias after a set binding",
        r#"function h(b){var r=[];switch(b){case 1:r.push(T(1));break;default:const z=[1];const J=z; const Z=L;function T(o){try{const M=Z;return M(1)}catch(e){return e.name+":"+e.message}}r.push(T(1),typeof J)}return r.join("|")}console.log(h(1),h(2));"#,
    ),
    (
        "a decoder alias after a function read",
        r#"function h(b){var r=[];switch(b){case 1:r.push(T(1));break;default:var J=T; const Z=L;function T(o){try{const M=Z;return M(1)}catch(e){return e.name+":"+e.message}}r.push(T(1),typeof J)}return r.join("|")}console.log(h(1),h(2));"#,
    ),
];

const KEYS_UNDER_A_TABLE: [(&str, &str); 3] = [
    (
        "a key object under an alias",
        r#"function main(n) {
  switch (n) {
    case 1: try { console.log(pick(990, 1)); } catch (e) { console.log(e.name) } break;
    default:
  const C = { aw: 890, ax: 7 };
  const D = C;
  function pick(a, b) { return dec(a - D.aw, b); }
  
  console.log(pick(990, 1), pick(991, 2), pick(996, 3));
  }
}
main(1); main(2);"#,
    ),
    (
        "a write in dead code",
        r#"function main(n) {
  switch (n) {
    case 1: try { console.log(pick(990, 1)); } catch (e) { console.log(e.name) } break;
    default:
  const C = { aw: 890, ax: 7 };
  const D = C;
  function pick(a, b) { return dec(a - D.aw, b); }
  if (pick(994, 1) !== pick(994, 2)) { C.aw = 891; }
  console.log(pick(990, 1), pick(991, 2), pick(996, 3));
  }
}
main(1); main(2);"#,
    ),
    (
        "a rebinding in dead code",
        r#"function main(n) {
  switch (n) {
    case 1: try { console.log(pick(990, 1)); } catch (e) { console.log(e.name) } break;
    default:
  let C = { aw: 890, ax: 7 };
  let D = C;
  function pick(a, b) { return dec(a - D.aw, b); }
  if (pick(994, 1) !== pick(994, 2)) { D = true; }
  console.log(pick(990, 1), pick(991, 2), pick(996, 3));
  }
}
main(1); main(2);"#,
    ),
];

const SAFE_READ: &str = "function h(b){switch(b){case 1:return 1;case 2:const d={abcde:function(a,b){return a!==b}};return d.abcde(b,1)}}console.log(h(1),h(2));";

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn wrong(rows: &[(&str, &str)], shared: &str) -> Vec<String> {
    let Some(node) = node_or_skip() else {
        return Vec::new();
    };
    let programs: Vec<_> = rows
        .iter()
        .map(|(label, source)| (label.to_string(), format!("{source}{shared}")))
        .collect();
    let default = |source: &str| lane(source, false);
    let unsafe_lane = |source: &str| lane(source, true);
    mismatches(
        &node,
        &programs,
        &[("default", &default), ("unsafe", &unsafe_lane)],
    )
}

#[test]
fn an_earlier_case_that_calls_a_function_reads_the_object_too_early() {
    assert_eq!(wrong(&KEY_OBJECTS, ""), Vec::<String>::new());
}

#[test]
fn an_earlier_case_that_calls_a_function_reads_an_alias_too_early() {
    assert_eq!(wrong(&ALIASES, ""), Vec::<String>::new());
}

#[test]
fn an_earlier_case_that_calls_a_function_reads_a_decoder_alias_too_early() {
    assert_eq!(wrong(&DECODER_ALIASES, DECODER), Vec::<String>::new());
}

#[test]
fn an_earlier_case_that_calls_a_function_reads_a_key_object_too_early() {
    assert_eq!(wrong(&KEYS_UNDER_A_TABLE, TABLE), Vec::<String>::new());
}

#[test]
fn a_read_after_the_declaration_in_its_own_case_is_still_inlined() {
    for unsafe_transforms in [false, true] {
        let out = lane(SAFE_READ, unsafe_transforms);
        assert!(!out.contains("abcde"), "{out}");
    }
}
