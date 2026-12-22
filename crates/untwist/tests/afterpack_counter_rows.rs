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

const COUNT_READERS: [&str; 20] = [
    "(ug(),console.log(\"a\"));console.log(ug());",
    "ug();var a=((p,q)=>((p=(ug(),\"v\")),(q=(ug(),p))))();console.log(a,[1,2].map(ug));",
    "const next=()=>ug();(ug(),ug(),console.log(\"x\"));console.log(next()>2?\"late\":\"early\");",
    "ug();ug();const o={get n(){return ug()}};(ug(),console.log(\"x\"));console.log(o.n);",
    "function f(){return ug()}(ug(),console.log(\"x\"));console.log(f());",
    "const s=ug;(ug(),console.log(\"x\"));console.log(s());",
    "(ug(),console.log(\"x\"));console.log(`${ug()}`,[ug()],{a:ug()});",
    "(ug(),ug(),console.log(\"x\"));if((ug(),ug())>3)console.log(\"big\");else console.log(\"small\");",
    "(ug(),console.log(\"x\"));for(let i=ug();i<4;i++)console.log(i);",
    "(ug(),console.log(\"x\"));function*g(){yield ug()}console.log([...g()]);",
    "(ug(),console.log(\"x\"));console.log(ug?.());",
    "(ug(),console.log(\"x\"));console.log(ug.call(null));",
    "(ug(),console.log(\"x\"));console.log(ug(1));",
    "(ug(),console.log(\"x\"));class A{static v=ug();w=ug()}console.log(A.v,new A().w);",
    "(ug(),console.log(\"x\"));setTimeout(()=>console.log(ug()),0);",
    "(ug(),console.log(\"x\"));if(ug()>1)console.log(\"t\");",
    "(ug(),console.log(\"x\"));console.log((console.log(\"y\"),ug()));",
    "(ug(),console.log(\"x\"));switch(ug()){case 2:console.log(\"two\");break;default:console.log(\"other\")}",
    "(ug(),console.log(\"x\"));console.log(((p,q)=>((p=(ug(),ug())),(q=(ug(),p))))());",
    "var u=5;(ug(),console.log(\"x\"));try{(ug(),u)()}catch(e){console.log(e.message)}console.log(ug());",
];

#[test]
fn a_count_that_a_kept_step_call_returns_keeps_every_step() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows: Vec<_> = COUNT_READERS
        .iter()
        .enumerate()
        .map(|(index, body)| (format!("count-reader-{index}.js"), counted(body)))
        .collect();
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_step_kept_only_for_its_quoted_text_lets_the_other_steps_go() {
    let source = counted(
        "var u=5;(ug(),console.log(\"x\"));try{(ug(),u)()}catch(e){console.log(e.message)}",
    );
    for code in both_lanes(&source) {
        assert_eq!(code.matches("ug()").count(), 1, "{code}");
    }
    node_equal("quoted-step.js", &source);
}

const COUNT_USERS: [&str; 9] = [
    "(ug(),console.log(\"x\"));console.log(Fv);",
    "(ug(),console.log(\"x\"));console.log(typeof Fv,Fv===1);",
    "const g=()=>Fv;(ug(),console.log(\"x\"));console.log(g());",
    "(ug(),console.log(\"x\"));Fv=7;(ug(),console.log(\"y\"));console.log(Fv);",
    "(ug(),console.log(\"x\"));console.log(Fv++,Fv);",
    "(ug(),console.log(\"x\"));console.log(eval(\"Fv\"));",
    "(ug(),console.log(\"x\"));console.log((0,eval)(\"typeof Fv\"),eval(\"ug()\"));",
    "with({Fv:9}){(ug(),console.log(\"x\"),console.log(Fv))}console.log(Fv);",
    "with({ug(){console.log(\"own\")}}){(ug(),console.log(\"x\"))}",
];

#[test]
fn a_counter_used_outside_its_step_keeps_every_step() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows: Vec<_> = COUNT_USERS
        .iter()
        .enumerate()
        .map(|(index, body)| (format!("count-user-{index}.js"), counted(body)))
        .collect();
    let dropped: Vec<_> = rows
        .iter()
        .filter(|(_, source)| both_lanes(source).iter().any(|code| !code.contains("ug()")))
        .map(|(label, _)| label.as_str())
        .collect();
    assert!(dropped.is_empty(), "{}", dropped.join("\n"));
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_step_never_gives_a_script_its_completion_value() {
    let evaluated = |code: &str| {
        format!(
            "console.log((0,eval)({}));",
            serde_json::to_string(code).unwrap()
        )
    };
    let sources = [
        counted("(ug(),console.log(\"x\"));ug();"),
        "5;(()=>{var Fv=0,ug=()=>Fv=Fv+1|0;ug();})();".to_string(),
        "var Fv=0,ug=()=>Fv=Fv+1|0;(ug(),console.log(\"x\"));ug();".to_string(),
    ];
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    for source in &sources {
        let input = node_rows::printed(&node, dir.path(), &evaluated(source)).unwrap();
        for code in both_lanes(source) {
            let output = node_rows::printed(&node, dir.path(), &evaluated(&code)).unwrap();
            if input != output {
                wrong.push(format!("{source}: {input:?} became {output:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const CYCLES: [&str; 3] = [
    "var Fv=0,ug=()=>Fv=Fv+1|0;import \"./other.mjs\";export function f(){(ug(),globalThis.console.log(\"ran\"));}(ug(),globalThis.console.log(\"a\"));f();",
    "let Fv=0;const ug=()=>Fv=Fv+1|0;import \"./other.mjs\";export function f(){ug();globalThis.console.log(\"ran\")}f();",
    "let Fv=0;const ug=()=>Fv=Fv+1|0;export*from\"./other.mjs\";export function f(){ug();globalThis.console.log(\"ran\")}f();",
];

#[test]
fn a_step_that_an_import_cycle_reaches_before_the_counter_still_throws() {
    let mut wrong = Vec::new();
    for source in CYCLES {
        let steps = source.matches("ug()").count();
        let kept = both_lanes(source).map(|code| code.matches("ug()").count());
        if kept.iter().any(|kept| *kept != steps) {
            wrong.push(format!("{source}: {steps} steps, kept {kept:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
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
