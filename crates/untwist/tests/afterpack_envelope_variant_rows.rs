use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const GREETING: &str = include_str!("../../../fixtures/afterpack-options/light--greeting-1.js");
const SHIFT: &str = "% 95";
const STEP: &str = "+ 1 | 0";
const COERCION: &str = "({} + \"\")";
const INNER: &str = "(_=>{";
const GLOBAL_CALL: &str = "})(globalThis);";
const DECODERS: &str = "(wb=>{";
const TEXTS: &str = "));})(";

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
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let rows = [(label.to_string(), source.to_string())];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn replaced(source: &str, from: &str, to: &str) -> String {
    assert!(source.contains(from), "{from} not in the fixture");
    source.replacen(from, to, 1)
}

fn position(source: &str, mark: &str) -> usize {
    source
        .find(mark)
        .unwrap_or_else(|| panic!("{mark} not in the fixture"))
}

fn with_body(source: &str, body: &str) -> String {
    let start = position(source, INNER) + INNER.len();
    let end = position(source, GLOBAL_CALL);
    format!("{}{body}{}", &source[..start], &source[end..])
}

fn without_decoders(source: &str) -> String {
    let start = position(source, DECODERS);
    let inner_end = position(source, GLOBAL_CALL) + GLOBAL_CALL.len();
    let texts = position(source, TEXTS) + TEXTS.len();
    format!(
        "{}{}}})({}",
        &source[..start],
        &source[start + DECODERS.len()..inner_end],
        &source[texts..]
    )
}

fn assert_decoded(label: &str, source: &str) {
    for code in both_lanes(source) {
        assert!(!code.contains(SHIFT), "{label}\n{code}");
        assert!(!code.contains(COERCION), "{label}\n{code}");
        assert!(!code.contains("(globalThis)"), "{label}\n{code}");
    }
    node_equal(label, source);
}

fn assert_kept(label: &str, source: &str) {
    for code in both_lanes(source) {
        assert!(code.contains(SHIFT), "{label}\n{code}");
    }
    node_equal(label, source);
}

#[test]
fn a_global_argument_behind_a_literal_test_still_names_the_global() {
    let source = replaced(GREETING, GLOBAL_CALL, "})(false?0:true?globalThis:1);");
    assert_decoded("literal-global.js", &source);
}

#[test]
fn a_global_argument_behind_an_unknown_test_keeps_the_envelope() {
    let source = replaced(GREETING, GLOBAL_CALL, "})(this?globalThis:globalThis);");
    assert_kept("unknown-global.js", &source);
}

#[test]
fn a_global_callee_picked_from_a_one_element_array_is_read() {
    let source = replaced(GREETING, INNER, "(0,(false&&[1]||[(_=>{");
    let source = replaced(&source, GLOBAL_CALL, "})])[0])(globalThis);");
    assert_decoded("picked-callee.js", &source);
}

#[test]
fn a_global_callee_picked_from_a_longer_array_keeps_the_envelope() {
    let source = replaced(GREETING, INNER, "([(_=>{");
    let source = replaced(
        &source,
        GLOBAL_CALL,
        "}),console.log(\"side\")][0])(globalThis);",
    );
    assert_kept("longer-array.js", &source);
}

#[test]
fn texts_behind_literal_tests_are_still_texts() {
    let source = replaced(GREETING, ")(\"\"[", ")((true?\"\":0)[");
    let source = replaced(&source, "\"m6\"[0]", "(false?\"x\":\"m6\")[true?0:1]");
    assert_decoded("literal-texts.js", &source);
}

#[test]
fn unused_decoders_go_with_their_envelope() {
    let source = with_body(GREETING, "_.console.log(\"plain\");");
    assert_decoded("unused-decoders.js", &source);
}

#[test]
fn an_envelope_without_decoders_goes() {
    let source = without_decoders(&with_body(GREETING, "_.console.log(\"plain\");"));
    assert_decoded("no-decoders.js", &source);
}

#[test]
fn an_envelope_without_decoders_that_reads_a_text_stays() {
    let source = without_decoders(&with_body(GREETING, "_.console.log(b);"));
    for code in both_lanes(&source) {
        assert!(code.contains(COERCION), "{code}");
    }
    node_equal("no-decoders-text.js", &source);
}

fn keyed(prelude: &str, body: &str) -> String {
    format!("(()=>{{var m=+globalThis.NaN|0;{prelude}var Fv=0,ug=()=>Fv=Fv+1|0;{body}}})();")
}

const COPIES: &str = "var a=((p,q)=>((p=(ug(),[1,2].join(\"-\"))),(q=(ug(),p))))();(ug(),console.log(a,m));m=String(m);console.log(m);";

#[test]
fn a_counter_after_a_numeric_key_prelude_loses_its_steps() {
    let source = keyed("m=m*54395+24373>>>0;m=m*33067+6276>>>0;", COPIES);
    for code in both_lanes(&source) {
        assert!(!code.contains(STEP), "{code}");
        assert!(!code.contains("ug"), "{code}");
    }
    node_equal("keyed-counter.js", &source);
}

#[test]
fn a_counter_after_a_prelude_that_calls_keeps_its_steps() {
    let source = keyed("function f(){return ug(),1}m=m*5+f()>>>0;", COPIES);
    for code in both_lanes(&source) {
        assert!(code.contains("ug"), "{code}");
    }
    node_equal("calling-prelude.js", &source);
}
