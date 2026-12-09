use untwist::{Options, Pipeline};
use untwist_testing::js_files_in;
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const GLOBAL: &str = "globalThis";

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
        for code in both_lanes(&source) {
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
