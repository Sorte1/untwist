use untwist::{Options, Pipeline};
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

fn node_equal(label: &str, source: &str) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows = [(label.to_string(), source.to_string())];
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn opaque(body: &str) -> String {
    format!(
        "(()=>{{var i=+globalThis.undefined>>>4,m=i+5;\
         const t=g=>{{try{{console.log(g());}}catch(e){{console.log(e.message);}}}};{body}}})();"
    )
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
fn a_forwarder_picked_out_of_a_wrapped_call_folds_once_built_ins_are_unpatched() {
    let source = opaque(
        "const F=(0||((rc)=>((p,f)=>(m^5||rc)(p,f))))((false&&[1]||[globalThis.RegExp])[0]);\
         t(()=>String(F(\"a+\",\"g\")));",
    );
    let [default, unsafe_code] = both_lanes(&source);
    assert!(!default.contains("m ^ 5"), "{default}");
    assert!(!unsafe_code.contains("m ^ 5"), "{unsafe_code}");
    assert!(!unsafe_code.contains("undefined"), "{unsafe_code}");
    node_equal("picked-forwarder.js", &source);
}

#[test]
fn a_forwarder_picked_out_of_a_number_keeps_its_opaque_text_in_the_default_lane() {
    let source = opaque(
        "const F=(0||((rc)=>((p,f)=>(m^5||rc)(p,f))))((false&&[1]||[7])[0]);\
         t(()=>F(\"a+\",\"g\"));",
    );
    let code = default_lane(&source);
    assert!(code.contains("m ^ 5 || rc"), "{code}");
    quoted_equal("picked-number.js", &source);
}

#[test]
fn a_trampoline_guarded_by_typeof_function_folds_in_both_lanes() {
    let source = opaque(
        "const g=\"function\";const tr=(u)=>{while(typeof u===g){u=(m^5||u)();}return u;};\
         t(()=>tr(()=>()=>3));t(()=>tr(4));",
    );
    for code in both_lanes(&source) {
        assert!(!code.contains(GLOBAL), "{code}");
    }
    node_equal("typeof-trampoline.js", &source);
}

#[test]
fn a_trampoline_whose_guard_does_not_cover_the_call_keeps_its_opaque_text_in_the_default_lane() {
    let source = opaque(
        "const tr=(u)=>{const h=()=>{u=5;};while(typeof u===\"function\"){h();u=(m^5||u)();}return u;};\
         const ob=(u)=>{while(typeof u===\"object\"){u=(m^5||u)();}return u;};\
         const ot=(u,w)=>{while(typeof w===\"function\"){w=(m^5||u)();}return w;};\
         t(()=>tr(()=>1));t(()=>ob({}));t(()=>ot(3,()=>1));",
    );
    let code = default_lane(&source);
    assert_eq!(code.matches("m ^ 5 || u").count(), 3, "{code}");
    quoted_equal("unguarded-trampoline.js", &source);
}

#[test]
fn a_trampoline_guard_against_a_written_text_keeps_its_opaque_text_in_the_default_lane() {
    let source = opaque(
        "let g=\"x\";const tr=(u)=>{while(typeof u===g){u=(m^5||u)();}return u;};\
         g=\"function\";t(()=>tr(()=>()=>1));",
    );
    let code = default_lane(&source);
    assert!(code.contains("m ^ 5 || u"), "{code}");
    quoted_equal("changed-guard-text.js", &source);
}

#[test]
fn a_forwarder_picked_out_of_an_array_that_is_always_truthy_folds_in_the_unsafe_lane() {
    let source = opaque(
        "const F=(0,(true&&[(rc)=>(p,f)=>(m^5||rc)(p,f)]||[9])[0])(globalThis.RegExp);\
         t(()=>String(F(\"b+\",\"y\")));",
    );
    let [default, unsafe_code] = both_lanes(&source);
    assert!(default.contains("m ^ 5 || rc"), "{default}");
    assert!(!unsafe_code.contains("m ^ 5"), "{unsafe_code}");
    assert!(!unsafe_code.contains("undefined"), "{unsafe_code}");
    node_equal("truthy-array-forwarder.js", &source);
}

#[test]
fn a_loop_helper_declared_behind_a_literal_test_binds_its_step() {
    let source = opaque(
        "const each=0||((o,step)=>{for(const k in o){const s=(m^5||step)(k);if(s)return s;}return 0;});\
         t(()=>each({a:1},(k)=>k+\"!\"));",
    );
    for code in both_lanes(&source) {
        assert!(!code.contains(GLOBAL), "{code}");
    }
    node_equal("literal-test-helper.js", &source);
}

#[test]
fn a_loop_helper_handed_a_number_keeps_its_opaque_text_in_the_default_lane() {
    let source = opaque(
        "const each=0||((o,step)=>{for(const k in o){const s=(m^5||step)(k);if(s)return s;}return 0;});\
         t(()=>each({a:1},(k)=>k));t(()=>each({a:1},4));",
    );
    let code = default_lane(&source);
    assert!(code.contains("m ^ 5 || step"), "{code}");
    quoted_equal("number-step.js", &source);
}

#[test]
fn a_pinned_step_picked_out_of_an_array_folds_to_the_step() {
    let source = opaque(
        "const each=(o,step)=>{for(const k in o){const s=(0,((m^5)!==0&&[887]||[step])[0])(k);if(s)return s;}return 0;};\
         t(()=>each({a:1},(k)=>k+\"!\"));",
    );
    for code in both_lanes(&source) {
        assert!(!code.contains("887"), "{code}");
        assert!(!code.contains(GLOBAL), "{code}");
    }
    node_equal("pinned-pick.js", &source);
}

#[test]
fn an_unpinned_or_unproven_pick_keeps_its_array_in_the_default_lane() {
    let source = opaque(
        "const each=(o,step)=>{for(const k in o){const s=((m^5)!==0&&[887]||[step])[0](k);if(s)return s;}return 0;};\
         const bad=(o,step)=>{for(const k in o){const s=(0,((m^5)!==0&&[887]||[step])[0])(k);if(s)return s;}return 0;};\
         t(()=>each({a:1},function(k){return this.length+k;}));t(()=>bad({a:1},(k)=>k));t(()=>bad({a:1},3));",
    );
    let [default, unsafe_code] = both_lanes(&source);
    assert!(default.contains("[step])[0](k)"), "{default}");
    assert!(default.contains("[step])[0])(k)"), "{default}");
    assert!(unsafe_code.contains("[step])[0](k)"), "{unsafe_code}");
    quoted_equal("unpinned-pick.js", &source);
}
