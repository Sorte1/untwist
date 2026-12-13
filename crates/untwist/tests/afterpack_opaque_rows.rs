use untwist::{Options, Pipeline};
use untwist_testing::js_files_in;
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const GLOBAL: &str = "globalThis";
const KEY_IN_A_CALLEE: [&str; 2] = ["medium--mixed-1.js", "hard--numbers-1.js"];
const BUILT_IN_CALLEE_DEFAULT: &str = "medium--strings-1.js";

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

fn both_lanes(source: &str) -> [String; 2] {
    [default_lane(source), unsafe_lane(source)]
}

fn node_equal_in(label: &str, source: &str, runs: &[Mode<'_>]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows = [(label.to_string(), source.to_string())];
    let wrong = node_rows::mismatches(&node, &rows, runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn node_equal(label: &str, source: &str) {
    node_equal_in(
        label,
        source,
        &[("default", &default_lane), ("unsafe", &unsafe_lane)],
    );
}

fn wrapped(body: &str) -> String {
    format!("(()=>{{{body}}})();")
}

fn quoted_equal(label: &str, source: &str) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows = [(label.to_string(), source.to_string())];
    let runs: [Mode<'_>; 1] = [("default", &default_lane)];
    let mut wrong = node_rows::mismatches(&node, &rows, &runs);
    wrong.extend(node_rows::quoted_text_mismatches(
        &node,
        label,
        source,
        ("unsafe", &unsafe_lane),
    ));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_opaque_value_and_its_key_fold_to_literals() {
    let source = wrapped(
        "var Fv=0,ug=()=>Fv=Fv+1|0,i3=+globalThis.undefined>>>4,m=i3;\
         m=m*4885+34609>>>0;m=m*40950+38399>>>0;\
         m=(~~(~~(i3*(i3+1))&~~1)===0?m:i3^228);\
         console.log(m,i3,~~(~~(i3*i3-i3)&~~1)!==0?\"odd\":\"even\");",
    );
    for code in both_lanes(&source) {
        assert!(!code.contains(GLOBAL), "{code}");
        assert!(!code.contains("i3"), "{code}");
        assert!(!code.contains("odd"), "{code}");
        assert!(code.contains("\"even\""), "{code}");
        assert!(code.contains("1417276949"), "{code}");
    }
    node_equal("opaque-key.js", &source);
}

#[test]
fn key_tests_resolve_to_their_value_or_their_number() {
    let source = wrapped(
        "var X=+globalThis.NaN&7,m=X;m=m*3+5>>>0;var t=()=>1;\
         console.log(m^5||t(),-5^-m||\"z\",m^9||t(),-0x5^m||\"w\");",
    );
    for code in both_lanes(&source) {
        assert!(!code.contains('^'), "{code}");
        assert!(code.contains("12"), "{code}");
        assert!(code.contains("\"z\""), "{code}");
    }
    node_equal("key-tests.js", &source);
}

#[test]
fn each_opaque_value_form_folds() {
    let forms = [
        "+globalThis.NaN&44811",
        "+globalThis.Infinity|0",
        "+globalThis.Infinity*2788|0",
        "~(~+globalThis.NaN|~15483)",
        "(+globalThis.NaN|0)+31851-31851",
        "~~(~~(X*X-X)&~~1)!==0?X^654:+(~(~(X*(X+2)*(X+4)%3)&~0)===0?globalThis:806).NaN|(X*(X+1)%2===0?544:3)",
        "~~(~~(X*(X+1))&~~1)===0?(~~(~~((X*X*X-X)%3)|~~0)!==0?~~(~~X&~~482):+(X!==X?(X+297):globalThis).NaN)&38296:741",
    ];
    for (index, form) in forms.iter().enumerate() {
        let source = wrapped(&format!("var X={form},k=X;k=k*9+1>>>0;console.log(X,k);"));
        for code in both_lanes(&source) {
            assert!(!code.contains(GLOBAL), "{form}\n{code}");
        }
        node_equal(&format!("opaque-form-{index}.js"), &source);
    }
}

#[test]
fn a_shadowed_global_object_keeps_the_value() {
    let source = format!(
        "(globalThis=>{})({{Infinity:7}});",
        wrapped("var X=+globalThis.Infinity|0;console.log(X);")
    );
    for code in both_lanes(&source) {
        assert!(code.contains(GLOBAL), "{code}");
    }
    node_equal("shadowed-global.js", &source);
}

#[test]
fn a_replaced_global_object_keeps_the_value_in_the_default_lane() {
    let replaced = format!(
        "globalThis.globalThis={{Infinity:5}};{}",
        wrapped("var X=+globalThis.Infinity|0;console.log(X);")
    );
    let assigned = format!(
        "globalThis={{NaN:9}};{}",
        wrapped("var X=+globalThis.NaN|0;console.log(X);")
    );
    for (label, source) in [
        ("replaced-global.js", replaced),
        ("assigned-global.js", assigned),
    ] {
        assert!(default_lane(&source).contains(".globalThis") || label == "assigned-global.js");
        assert!(
            default_lane(&source).matches(GLOBAL).count() >= 2,
            "{label}"
        );
        node_equal_in(label, &source, &[("default", &default_lane)]);
    }
}

#[test]
fn an_aliased_global_object_keeps_the_value_unless_the_value_runs_first() {
    let late = format!(
        "((g)=>{{g.globalThis={{NaN:9}}}})(globalThis);{}",
        wrapped("var X=+globalThis.NaN|0;console.log(X);")
    );
    let first = format!(
        "var a;{}((g)=>{{console.log(g.x)}})(globalThis);",
        wrapped("var X=+globalThis.NaN|0;console.log(X);")
    );
    assert!(
        default_lane(&late).contains("NaN"),
        "{}",
        default_lane(&late)
    );
    node_equal_in("aliased-late.js", &late, &[("default", &default_lane)]);
    for code in both_lanes(&first) {
        assert!(!code.contains("NaN"), "{code}");
    }
    node_equal("aliased-first.js", &first);
}

#[test]
fn a_key_written_later_is_kept() {
    let source = wrapped("var m=+globalThis.NaN&5;console.log(m);m=3;console.log(m);");
    for code in both_lanes(&source) {
        assert!(code.contains(GLOBAL), "{code}");
    }
    node_equal("key-written-later.js", &source);
}

#[test]
fn a_predicate_over_a_value_that_is_not_constant_is_kept() {
    let source = wrapped(
        "var X=+globalThis.undefined>>>4;var y=Math.random()>2?1:0;\
         console.log(X,~~(~~(y*(y+1))&~~1)===0?\"a\":\"b\");",
    );
    for code in both_lanes(&source) {
        assert!(!code.contains(GLOBAL), "{code}");
        assert!(code.contains("Math.random"), "{code}");
        assert!(code.contains("y + 1"), "{code}");
    }
    node_equal("non-constant-predicate.js", &source);
}

#[test]
fn a_counter_written_by_its_step_is_not_folded() {
    let source = wrapped("var Fv=0,ug=()=>Fv=Fv+1|0,X=+globalThis.NaN|0;ug();console.log(Fv,X);");
    for code in both_lanes(&source) {
        assert!(!code.contains(GLOBAL), "{code}");
        assert!(code.contains("Fv"), "{code}");
    }
    node_equal("counter-not-folded.js", &source);
}

#[test]
fn a_deleted_or_dead_zone_value_is_kept() {
    let deleted = wrapped("var X=+globalThis.NaN|0;console.log(delete X,X);");
    let dead_zone = wrapped("let X=+globalThis.NaN|X;console.log(X);");
    for code in both_lanes(&deleted) {
        assert!(code.contains("delete"), "{code}");
    }
    node_equal("deleted-value.js", &deleted);
    node_equal("dead-zone-value.js", &dead_zone);
}

#[test]
fn a_top_level_or_infinite_value_is_kept() {
    let top = "var X=+globalThis.NaN|0;console.log(X);";
    let infinite = wrapped("var X=+globalThis.Infinity;console.log(X);");
    for code in both_lanes(top) {
        assert!(code.contains(GLOBAL), "{code}");
    }
    node_equal("top-level-value.js", top);
    node_equal("infinite-value.js", &infinite);
}

#[test]
fn medium_fixtures_lose_their_opaque_values() {
    let fixtures: Vec<_> = js_files_in("fixtures/afterpack")
        .into_iter()
        .filter(|(label, _)| !label.contains("light--"))
        .collect();
    assert_eq!(fixtures.len(), 24);
    for (label, source) in fixtures {
        if KEY_IN_A_CALLEE.iter().any(|name| label.ends_with(name)) {
            continue;
        }
        let [default, unsafe_code] = both_lanes(&source);
        let lanes = match label.ends_with(BUILT_IN_CALLEE_DEFAULT) {
            true => vec![unsafe_code],
            false => vec![default, unsafe_code],
        };
        for code in lanes {
            for read in [
                "globalThis.undefined",
                "globalThis.NaN",
                "globalThis.Infinity",
            ] {
                assert!(!code.contains(read), "{label}: {read}");
            }
        }
    }
}

#[test]
fn parameters_and_arguments_are_not_read_as_undefined() {
    let rows = [
        (
            "plain-parameter.js",
            "function clamp(x){var y=x|0,big=globalThis.Infinity;return y>100?big:y;}\
             console.log(clamp(7),clamp(500));",
        ),
        (
            "rest-parameter.js",
            "function f(...x){var y=+globalThis.undefined>>>4,z=x+y;return z;}console.log(f(1,2));",
        ),
        (
            "destructured-parameter.js",
            "function f({x}){var y=x|0,n=+globalThis.NaN|0,z=y+n;return z;}console.log(f({x:9}));",
        ),
        (
            "defaulted-parameter.js",
            "function f(x=3){var y=x|0,n=+globalThis.NaN|0,z=y+n;return z;}console.log(f(),f(4));",
        ),
        (
            "arrow-parameter.js",
            "const f=x=>{var y=x|0,n=+globalThis.NaN|0,z=y+n;return z;};console.log(f(6));",
        ),
        (
            "let-prelude.js",
            "function f(x){let y=x|0,n=+globalThis.NaN|0,z=y+n;return z;}console.log(f(5));",
        ),
        (
            "var-arguments.js",
            "(function(){var arguments;var i=+globalThis.undefined>>>4,n=!arguments+i;\
             console.log(n);})(1);",
        ),
    ];
    for (label, source) in rows {
        node_equal(label, source);
    }
}

#[test]
fn an_annex_b_block_function_writes_the_prelude_name() {
    let source = "(function(){var i=+globalThis.undefined>>>4,m=i+5;var before=m;\
                  {function m(){}}console.log(before,m,typeof m);})();";
    for code in both_lanes(source) {
        assert!(code.contains("typeof m"), "{code}");
    }
    node_equal("annex-b-prelude.js", source);
}

#[test]
fn a_function_expression_called_again_keeps_its_global_reads() {
    let named = "(function f(){var i=+globalThis.undefined>>>4,m=i+5;console.log(m);\
                 if(!this.done){this.done=true;this.globalThis={undefined:64};f();}})();";
    let callee = "var again;(function(){again=arguments.callee;\
                  var i=+globalThis.undefined>>>4,m=i+5;console.log(m);})();\
                  (function(){this.globalThis={undefined:64};})();again();";
    for (label, source) in [
        ("reentered-named.js", named),
        ("reentered-callee.js", callee),
    ] {
        node_equal_in(label, source, &[("default", &default_lane)]);
    }
}

#[test]
fn reads_the_engine_names_in_error_text_keep_their_binding() {
    let source = wrapped(
        "var i=+globalThis.undefined>>>4,m=i+5,o={};\
         const t=f=>{try{f();}catch(e){console.log(e.message);}};\
         t(()=>m());t(()=>new m());t(()=>{for(const z of m){}});t(()=>[...m]);\
         t(()=>{const [a]=m;});t(()=>o[m^5]());t(()=>m.foo());t(()=>m`a`);\
         console.log(m+1);",
    );
    node_equal("error-text.js", &source);
}

#[test]
fn a_read_the_engine_prints_as_an_intermediate_value_still_folds() {
    let source = wrapped(
        "var i=+globalThis.undefined>>>4,m=i+5,o={f:()=>1};\
         const t=f=>{try{f();}catch(e){console.log(e.message);}};\
         t(()=>o[m===5?\"f\":\"g\"]());",
    );
    for code in both_lanes(&source) {
        assert!(!code.contains(GLOBAL), "{code}");
    }
    node_equal("intermediate-value.js", &source);
}

#[test]
fn a_key_read_inside_a_callee_keeps_its_prelude_unless_unsafe_proves_the_callee() {
    let (_, source) = js_files_in("fixtures/afterpack")
        .into_iter()
        .find(|(label, _)| label.ends_with(KEY_IN_A_CALLEE[1]))
        .expect("the fixture");
    let [default, unsafe_code] = both_lanes(&source);
    assert!(default.contains("globalThis.NaN"), "{default}");
    assert!(default.contains("|| area)("), "{default}");
    assert!(!unsafe_code.contains("|| area)("), "{unsafe_code}");
}

#[test]
fn a_callee_that_is_provably_a_function_still_folds_in_the_default_lane() {
    let source = wrapped(
        "var i=+globalThis.undefined>>>4,m=i+5,x=3;function f(){return \"f\";}\
         const t=g=>{try{console.log(g());}catch(e){console.log(e.message);}};\
         t(()=>(m^5||f)());t(()=>(m,f)());t(()=>[m^5||f][0]());t(()=>(m^5||x)());",
    );
    for code in [default_lane(&source)] {
        assert!(code.contains("m ^ 5 || x"), "{code}");
        assert!(!code.contains("m ^ 5 || f"), "{code}");
    }
    quoted_equal("callable-callee.js", &source);
}

#[test]
fn a_callee_parameter_every_call_binds_to_a_function_still_folds() {
    let source = wrapped(
        "var i=+globalThis.undefined>>>4,m=i+5;\
         const each=(o,step)=>{for(const k in o){const s=(m^5||step)(k);if(s)return s;}return 0;};\
         console.log(each({a:1},(k)=>k+\"!\"));",
    );
    for code in both_lanes(&source) {
        assert!(!code.contains(GLOBAL), "{code}");
    }
    node_equal("bound-step.js", &source);
}
