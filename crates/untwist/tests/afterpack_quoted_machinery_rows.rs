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
    assert!(code.contains("return q = p"), "{code}");
}
