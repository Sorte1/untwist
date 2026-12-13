use untwist::{Options, Pipeline};
use untwist_testing::js_files_in;
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const STEP: &str = "+ 1 | 0";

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

fn counted(body: &str) -> String {
    format!("(()=>{{var Fv=0,ug=()=>Fv=Fv+1|0;{body}}})();")
}

fn node_equal(label: &str, source: &str) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let rows = [(label.to_string(), source.to_string())];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn both_lanes(source: &str) -> [String; 2] {
    [default_lane(source), unsafe_lane(source)]
}

#[test]
fn unread_counter_steps_and_copy_chains_go() {
    let source = counted(
        "var a=((p,q,r)=>((p=(ug(),[1,2].join(\"-\"))),(q=(ug(),p)),(r=(ug(),q))))();\
         (ug(),console.log(a));\
         console.log(((s,t)=>((s=(ug(),(console.log(\"side\"),7))),(t=(ug(),s))))());",
    );
    for code in both_lanes(&source) {
        assert!(!code.contains(STEP), "{code}");
        assert!(!code.contains("ug"), "{code}");
        assert_eq!(code.matches("=>").count(), 1, "{code}");
    }
    node_equal("unread-counter.js", &source);
}

#[test]
fn a_counter_that_is_read_keeps_its_steps() {
    let source = counted("var a=((p,q)=>((p=(ug(),\"v\")),(q=(ug(),p))))();console.log(a,Fv);");
    for code in both_lanes(&source) {
        assert!(code.contains(STEP), "{code}");
        assert!(code.contains("ug()"), "{code}");
    }
    node_equal("read-counter.js", &source);
}

#[test]
fn a_value_that_reads_a_parameter_keeps_its_arrow() {
    let source = counted("var a=((p,q)=>((p=(ug(),2)),(q=(ug(),p+1))))();console.log(a);");
    for code in both_lanes(&source) {
        assert!(code.contains("=>"), "{code}");
    }
    node_equal("reads-parameter.js", &source);
}

#[test]
fn a_parameter_that_shadows_an_outer_name_is_not_read_through() {
    let source = counted("var t=5;var a=((t,u)=>((u=(ug(),t))))();console.log(a);");
    for code in both_lanes(&source) {
        assert!(!code.contains("console.log(5)"), "{code}");
    }
    node_equal("shadowing-parameter.js", &source);
}

#[test]
fn an_anonymous_function_keeps_its_name_in_the_default_lane() {
    let stepped =
        counted("var f=((g,h)=>((g=(ug(),function(){})),(h=(ug(),g))))();console.log(f.name);");
    let named =
        counted("var f=((g,h)=>(ug(),(g=function(){}),(h=(ug(),g))))();console.log(f.name);");
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 1] = [("default", &default_lane)];
    let rows = [
        ("anonymous-stepped.js".to_string(), stepped),
        ("anonymous-named.js".to_string(), named),
    ];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_method_copied_out_is_still_called_without_its_object() {
    let source = counted(
        "var o={m(){return this===o}};console.log(((p,q)=>((p=(ug(),o.m)),(q=(ug(),p))))()());",
    );
    for code in both_lanes(&source) {
        assert!(!code.contains(STEP), "{code}");
    }
    node_equal("method-callee.js", &source);
}

#[test]
fn a_step_passed_as_a_value_keeps_the_counter() {
    let source = counted("[1,2].forEach(ug);(ug(),console.log(\"x\"));");
    for code in both_lanes(&source) {
        assert!(code.contains(STEP), "{code}");
    }
    node_equal("step-as-value.js", &source);
}

#[test]
fn a_lexical_local_read_before_its_declaration_keeps_the_arrow() {
    let source = counted(
        "try{console.log((p=>{ug();p=q;const q=1;return p})())}catch(e){console.log(e.name)}",
    );
    for code in both_lanes(&source) {
        assert!(code.contains("=>"), "{code}");
    }
    node_equal("lexical-before-declaration.js", &source);
}

#[test]
fn medium_fixtures_lose_their_counters() {
    let medium: Vec<_> = js_files_in("fixtures/afterpack")
        .into_iter()
        .filter(|(label, _)| label.contains("medium--"))
        .collect();
    assert_eq!(medium.len(), 8);
    for (label, source) in medium {
        for code in both_lanes(&source) {
            assert!(!code.contains(STEP), "{label}\n{code}");
        }
    }
}

#[test]
fn an_annex_b_block_function_overwriting_the_step_keeps_its_calls() {
    let source = "(function(){var c=0,s=()=>c=c+1|0;s();\
                  {function s(){console.log(\"block fn\");}}s();})();";
    for code in both_lanes(source) {
        assert!(code.contains("block fn"), "{code}");
    }
    node_equal("annex-b-step.js", source);
}

#[test]
fn a_step_inside_a_callee_keeps_the_error_text() {
    let source = counted(
        "var x=3;try{(ug(),x)();}catch(e){console.log(e.message);}\
         try{new (ug(),x)();}catch(e){console.log(e.message);}ug();",
    );
    node_equal("callee-step.js", &source);
}

#[test]
fn a_step_at_a_quoted_site_stays_while_the_other_steps_go() {
    let source = counted(
        "var u=5,o=void 0;var a=((p,q)=>((p=(ug(),[1,2])),(q=(ug(),p))))();(ug(),console.log(a.join(\"-\")));\
         try{console.log([...(ug(),u)]);}catch(e){console.log(e.message);}\
         try{const {k}=(ug(),o);}catch(e){console.log(e.message);}",
    );
    for code in both_lanes(&source) {
        assert!(code.contains(STEP), "{code}");
        assert_eq!(code.matches("ug()").count(), 2, "{code}");
        assert_eq!(code.matches("=>").count(), 2, "{code}");
    }
    node_equal("quoted-step-partial.js", &source);
}
