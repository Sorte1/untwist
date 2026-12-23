use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const MESSAGE: &str = "message ";

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn default_lane(source: &str) -> String {
    lane(source, false)
}

fn unsafe_lane(source: &str) -> String {
    lane(source, true)
}

const TRY: &str = "const t=g=>{console.log(\"before\");try{g();console.log(\"no throw\");}\
     catch(e){console.log(\"type \"+e.constructor.name);console.log(\"message \"+e.message);}\
     console.log(\"after\");};";

fn opaque(body: &str) -> String {
    format!(
        "(()=>{{var i=+globalThis.undefined>>>4,m=i+5;\
         const t=g=>{{console.log(\"before\");try{{g();console.log(\"no throw\");}}\
         catch(e){{console.log(\"type \"+e.constructor.name);console.log(\"{MESSAGE}\"+e.message);}}\
         console.log(\"after\");}};{body}}})();"
    )
}

fn counted(body: &str) -> String {
    format!("(()=>{{var Fv=0,ug=()=>Fv=Fv+1|0;{TRY}{body}}})();")
}

fn default_equal(label: &str, source: &str) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 1] = [("default", &default_lane)];
    let rows = [(label.to_string(), source.to_string())];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn without_messages(printed: &str) -> String {
    printed
        .lines()
        .filter(|line| !line.starts_with(MESSAGE))
        .collect::<Vec<_>>()
        .join("\n")
}

fn messages(printed: &str) -> Vec<String> {
    printed
        .lines()
        .filter_map(|line| line.strip_prefix(MESSAGE))
        .map(str::to_string)
        .collect()
}

fn quoted_text_only_differs(source: &str, before: &[&str], after: &[&str]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let input = node_rows::printed(&node, dir.path(), source).unwrap();
    let code = unsafe_lane(source);
    let output = node_rows::printed(&node, dir.path(), &code).unwrap();
    assert_eq!(
        without_messages(&input),
        without_messages(&output),
        "{code}"
    );
    let (input, output) = (messages(&input), messages(&output));
    for text in before {
        assert!(input.iter().any(|m| m == text), "{input:?}");
    }
    assert!(
        after.iter().any(|text| output.iter().any(|m| m == text)),
        "{output:?}\n{code}"
    );
    assert!(output.iter().all(|m| !m.contains("m ^ 5")), "{output:?}");
}

#[test]
fn an_opaque_test_in_a_member_callee_folds_under_unsafe_with_only_the_quoted_text_changed() {
    let source = opaque(
        "const o={};const k=\"nope\";t(()=>(m^5||o)[k]());t(()=>(m^5||console).log(\"ok\"));",
    );
    let code = unsafe_lane(&source);
    assert!(!code.contains("m ^ 5"), "{code}");
    assert!(!code.contains("undefined"), "{code}");
    quoted_text_only_differs(
        &source,
        &["((m ^ 5) || o)[k] is not a function"],
        &["o[k] is not a function", "o.nope is not a function"],
    );
}

#[test]
fn an_opaque_test_in_a_has_instance_helper_folds_under_unsafe() {
    let source = opaque(
        "const j=((G)=>((sk)=>((a,b)=>(m^5||b)[m^5||sk](a)))(G&&G.hasInstance))(globalThis.Symbol);\
         class A{}t(()=>console.log(j(new A(),A)));t(()=>j(1,{}));",
    );
    let code = unsafe_lane(&source);
    assert!(!code.contains("m ^ 5"), "{code}");
    quoted_text_only_differs(
        &source,
        &["((m ^ 5) || b)[((m ^ 5) || sk)] is not a function"],
        &["b[sk] is not a function"],
    );
}

#[test]
fn an_opaque_test_in_a_new_target_folds_under_unsafe() {
    let source = opaque(
        "const o={};t(()=>new (m^5||o)());t(()=>console.log(new (m^5||Date)(0).getTime()));",
    );
    let code = unsafe_lane(&source);
    assert!(!code.contains("m ^ 5"), "{code}");
    quoted_text_only_differs(
        &source,
        &["((m ^ 5) || o) is not a constructor"],
        &["o is not a constructor"],
    );
}

#[test]
fn an_opaque_test_under_a_spread_a_for_of_or_a_destructuring_folds_under_unsafe() {
    let source = opaque(
        "const n={};t(()=>[...(m^5||n)]);t(()=>{for(const x of (m^5||n)){}});\
         t(()=>{const [a]=(m^5||n);});t(()=>console.log([...(m^5||\"ab\")]));",
    );
    let code = unsafe_lane(&source);
    assert!(!code.contains("m ^ 5"), "{code}");
    quoted_text_only_differs(
        &source,
        &["((m ^ 5) || n) is not iterable"],
        &["n is not iterable"],
    );
}

#[test]
fn a_copy_chain_under_a_spread_collapses_under_unsafe() {
    let source = counted(
        "const o={g(){return 5;}};function* r(){yield 1;yield 2;}\
         t(()=>console.log([...((p,q)=>((p=(ug(),r())),(q=(ug(),p))))()].join(\"-\")));\
         t(()=>[...((p,q)=>((p=(ug(),o.g())),(q=(ug(),p))))()]);",
    );
    let code = unsafe_lane(&source);
    assert!(!code.contains("ug"), "{code}");
    quoted_text_only_differs(
        &source,
        &["(intermediate value) is not a function or its return value is not iterable"],
        &["o.g is not a function or its return value is not iterable"],
    );
}

#[test]
fn a_tagged_template_or_yield_star_keeps_its_opaque_text_under_unsafe() {
    let source = opaque(
        "const o={};t(()=>(m^5||o)`x`);\
         t(()=>{const it=(function*(){yield*(m^5||o);})();it.next();});",
    );
    let code = unsafe_lane(&source);
    assert_eq!(code.matches("m ^ 5").count(), 2, "{code}");
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        node_rows::printed(&node, dir.path(), &source).unwrap(),
        node_rows::printed(&node, dir.path(), &code).unwrap()
    );
}

fn unsafe_equal(label: &str, source: &str) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let rows = [(label.to_string(), source.to_string())];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_opaque_test_under_typeof_or_delete_never_becomes_a_bare_name() {
    let source = opaque(
        "globalThis.a1=1;globalThis.a2=2;globalThis.a3=3;\
         t(()=>console.log(typeof (m^5||gone1)));t(()=>console.log(typeof (m^4&&gone2)));\
         t(()=>console.log(typeof ((m^5||(gone3)))));t(()=>console.log(typeof (m^5||(m^5||gone4))));\
         t(()=>console.log(delete (m^5||a1),typeof a1));t(()=>console.log(delete (m^4&&a2),typeof a2));\
         t(()=>console.log(delete ((m^5||a3)),typeof a3));\
         t(()=>{const r=typeof (m^5||late);let late=1;console.log(r);});",
    );
    let code = unsafe_lane(&source);
    assert!(!code.contains("globalThis.undefined"), "{code}");
    unsafe_equal("typeof-delete-operand.js", &source);
}

#[test]
fn an_opaque_test_under_delete_stays_valid_strict_code() {
    let source = format!(
        "\"use strict\";{}",
        opaque("let q=Date.now();q++;console.log(delete (m^5||q),delete ((m^4&&q)),typeof q);")
    );
    unsafe_equal("strict-delete-operand.js", &source);
}

#[test]
fn an_opaque_test_under_typeof_or_delete_still_settles_to_a_value() {
    let source = opaque("console.log(typeof (m^5||\"text\"),delete (m^5||7),typeof (m^4||gone));");
    let code = unsafe_lane(&source);
    assert!(!code.contains("m ^"), "{code}");
    unsafe_equal("typeof-value.js", &source);
}

#[test]
fn the_default_lane_keeps_every_quoted_opaque_text() {
    let sources = [
        opaque("const o={};const k=\"nope\";t(()=>(m^5||o)[k]());"),
        opaque("const o={};t(()=>new (m^5||o)());"),
        opaque("const n={};t(()=>[...(m^5||n)]);t(()=>{for(const x of (m^5||n)){}});t(()=>{const [a]=(m^5||n);});"),
        opaque(
            "const j=((G)=>((sk)=>((a,b)=>(m^5||b)[m^5||sk](a)))(G&&G.hasInstance))(globalThis.Symbol);t(()=>j(1,{}));",
        ),
    ];
    for (index, source) in sources.iter().enumerate() {
        let code = default_lane(source);
        assert!(code.contains("m ^ 5"), "{code}");
        default_equal(&format!("default-quoted-{index}.js"), source);
    }
    let chain =
        counted("const o={g(){return 5;}};t(()=>[...((p,q)=>((p=(ug(),o.g())),(q=(ug(),p))))()]);");
    let code = default_lane(&chain);
    assert!(code.contains("(p = o.g(), q = p)"), "{code}");
    default_equal("default-quoted-chain.js", &chain);
}

#[test]
fn a_predicate_pick_in_a_has_instance_key_folds_under_unsafe() {
    let source = opaque(
        "const j=((G)=>((sk)=>((a,b)=>b[((m*(m+3)%2|0)!==0&&[m^276]||[sk])[0]](a)))(G&&G.hasInstance))(globalThis.Symbol);\
         class A{}t(()=>console.log(j(new A(),A)));t(()=>j(1,{}));",
    );
    let code = unsafe_lane(&source);
    assert!(!code.contains("% 2"), "{code}");
    quoted_text_only_differs(
        &source,
        &["b[(((!((((m * (m + 3)) % 2) | 0) === 0)) && [(m ^ 276)]) || [sk])[0]] is not a function"],
        &["b[sk] is not a function"],
    );
}

#[test]
fn a_predicate_pick_under_new_spread_or_destructuring_folds_under_unsafe() {
    let source = opaque(
        "const o={};t(()=>new (((m*(m+1)%2|0)===0&&[o]||[m])[0])());\
         t(()=>[...((m*(m+1)%2|0)===0&&[o]||[m])[0]]);\
         t(()=>{const [a]=((m*(m+2)*(m+4)%3|0)!==0&&[m]||[o])[0];});\
         t(()=>console.log([...((m*(m+1)%2|0)===0&&[\"ab\"]||[m])[0]]));",
    );
    let code = unsafe_lane(&source);
    assert!(!code.contains("% 2"), "{code}");
    assert!(!code.contains("% 3"), "{code}");
    quoted_text_only_differs(
        &source,
        &["((((((m * (m + 1)) % 2) | 0) === 0) && [o]) || [m])[0] is not a constructor"],
        &["o is not a constructor", "o is not iterable"],
    );
}

#[test]
fn a_predicate_pick_called_directly_keeps_the_array_as_this() {
    let source = opaque(
        "function f(){return Array.isArray(this);}\
         t(()=>console.log(((m*(m+1)%2|0)===0&&[f]||[m])[0]()));",
    );
    let code = unsafe_lane(&source);
    assert!(code.contains("[0]()"), "{code}");
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        node_rows::printed(&node, dir.path(), &source).unwrap(),
        node_rows::printed(&node, dir.path(), &code).unwrap()
    );
}

fn unsafe_code_like_node(source: &str) -> String {
    let code = unsafe_lane(source);
    let Some(node) = node_or_skip() else {
        return code;
    };
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        node_rows::printed(&node, dir.path(), source).unwrap(),
        node_rows::printed(&node, dir.path(), &code).unwrap(),
        "{code}"
    );
    code
}

#[test]
fn a_predicate_pick_under_typeof_still_throws_for_a_missing_name() {
    for pick in [
        "((m*(m+1)%2|0)===0&&[missing]||[m])[0]",
        "(((m*(m+1)%2|0)!==0&&[m]||[missing])[0])",
    ] {
        let code = unsafe_code_like_node(&opaque(&format!("t(()=>console.log(typeof {pick}));")));
        assert!(!code.contains("typeof missing"), "{code}");
    }
}

#[test]
fn a_predicate_pick_under_delete_removes_only_the_array_element() {
    let source = opaque(
        "globalThis.gy=1;const o={a:1};\
         t(()=>console.log(delete ((m*(m+1)%2|0)===0&&[gy]||[m])[0],typeof gy));\
         t(()=>console.log(delete (((m*(m+1)%2|0)===0&&[o.a]||[m])[0]),o.a));",
    );
    let code = unsafe_code_like_node(&source);
    assert!(!code.contains("delete gy"), "{code}");
    assert!(!code.contains("delete o.a"), "{code}");
}

#[test]
fn a_predicate_pick_under_delete_still_parses_in_strict_code() {
    unsafe_code_like_node(&opaque(
        "t(()=>{\"use strict\";let q=Date.now();q++;\
         console.log(delete ((m*(m+1)%2|0)===0&&[q]||[m])[0],typeof q);});",
    ));
}

#[test]
fn a_predicate_pick_of_a_method_never_gains_its_object_as_this() {
    unsafe_code_like_node(&opaque(
        "const o={f(){\"use strict\";return this===o;}};\
         t(()=>console.log((0,((m*(m+1)%2|0)===0&&[o.f]||[m])[0])()));\
         t(()=>console.log((m^5||((m*(m+1)%2|0)===0&&[o.f]||[m])[0])()));\
         t(()=>console.log(((m*(m+1)%2|0)===0&&[o.f]||[m])[0]?.()));\
         t(()=>console.log(((m*(m+1)%2|0)===0&&[o.f]||[m])[0]`x`));\
         t(()=>console.log(((m*(m+1)%2|0)===0&&[o]||[m])[0].f()));",
    ));
}

#[test]
fn a_predicate_pick_in_a_function_that_runs_again_keeps_its_value() {
    let source = opaque(
        "let later;const n={};\
         const e=(function r(v){later=r;return v?((m*(m+1)%2|0)===0&&[v]||[m])[0]:0;})(0);\
         t(()=>console.log(e,later(3)));t(()=>[...later(n)]);",
    );
    let code = unsafe_code_like_node(&source);
    assert!(!code.contains("% 2"), "{code}");
}

#[test]
fn the_default_lane_keeps_every_quoted_predicate_pick() {
    let sources = [
        opaque(
            "const j=((G)=>((sk)=>((a,b)=>b[((m*(m+3)%2|0)!==0&&[m^276]||[sk])[0]](a)))(G&&G.hasInstance))(globalThis.Symbol);t(()=>j(1,{}));",
        ),
        opaque("const o={};t(()=>new (((m*(m+1)%2|0)===0&&[o]||[m])[0])());"),
        opaque("const o={};t(()=>[...((m*(m+1)%2|0)===0&&[o]||[m])[0]]);"),
    ];
    for (index, source) in sources.iter().enumerate() {
        let code = default_lane(source);
        assert!(code.contains("% 2"), "{code}");
        default_equal(&format!("default-predicate-{index}.js"), source);
    }
}

#[test]
fn an_opaque_value_before_a_built_in_callee_folds_under_unsafe() {
    let source = opaque(
        "t(()=>console.log((m^5,globalThis.isNaN)(\"x\"),(m^5,globalThis.parseInt)(\"7\")));\
         t(()=>console.log((m^5,globalThis.Function)(\"r\",\"return r*2\")(21)));",
    );
    let code = unsafe_lane(&source);
    assert!(!code.contains("m ^ 5"), "{code}");
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        node_rows::printed(&node, dir.path(), &source).unwrap(),
        node_rows::printed(&node, dir.path(), &code).unwrap()
    );
    default_equal("built-in-callee.js", &source);
}

#[test]
fn an_opaque_test_that_settles_to_its_number_keeps_its_quoted_text_under_unsafe() {
    let source = opaque("const x=3;t(()=>(m^7||x)());t(()=>[...(m^7||x)]);");
    let code = unsafe_code_like_node(&source);
    assert!(code.contains("m ^ 7"), "{code}");
}

#[test]
fn an_opaque_test_in_a_for_await_or_before_a_nullish_literal_keeps_its_message_under_unsafe() {
    unsafe_code_like_node(&opaque(
        "t(()=>{const [a]=(m^5||null);});t(()=>{const [a]=(m^5||void 0);});t(()=>[...(m^5||null)]);\
         (async()=>{try{for await(const x of (m^5||5));}catch(e){console.log(e.message);}\
         try{for await(const x of (m^5||null));}catch(e){console.log(e.message);}})();",
    ));
}
