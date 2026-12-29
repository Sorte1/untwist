use untwist::{Options, Pipeline};
use untwist_testing::js_files_in;
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const UNPROVEN: &str = "strings";
const PASSED_AS_A_VALUE: &str = "control";
const SAMPLES: [&str; 5] = ["functions", "mixed", "objects", "greeting", "numbers"];
const HANG: &str = "else{while(true){}}";
const THROW: &str = "else{throw new Error('changed')}";
const FALLBACK: &str = "MathImulPolyfill";

fn run(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn default_lane(source: &str) -> String {
    run(source, false)
}

fn unsafe_lane(source: &str) -> String {
    run(source, true)
}

fn flattened(sample: &str) -> String {
    let name = format!("cff+lock-integrity--{sample}-1.js");
    js_files_in("fixtures/js-confuser")
        .into_iter()
        .find(|(found, _)| found.ends_with(&format!("/{name}")))
        .map(|(_, source)| source)
        .unwrap_or_else(|| panic!("{name} is missing"))
}

fn throwing() -> String {
    let source = flattened("strings");
    assert_eq!(source.matches(HANG).count(), 1);
    source.replacen(HANG, THROW, 1)
}

fn wrong_number(source: &str) -> String {
    let at = source.find(THROW).expect("a guard");
    let open = source[..at].rfind("===").expect("an equality") + 3;
    let digit = if &source[open..=open] == "1" {
        "2"
    } else {
        "1"
    };
    format!("{}{digit}{}", &source[..open], &source[open + 1..])
}

fn fallback_seen_otherwise() -> Vec<(String, String)> {
    let source = throwing();
    [
        ("called", format!("console.log({FALLBACK}(3,4));")),
        (
            "held by another name",
            format!("var held={FALLBACK};console.log(held(5,6),held.name);"),
        ),
        (
            "text read",
            format!("console.log({FALLBACK}.toString().length);"),
        ),
        ("reassigned", format!("{FALLBACK}=function(){{return 1}};")),
        ("given a property", format!("{FALLBACK}.seen=1;")),
        (
            "declared twice",
            format!("function {FALLBACK}(){{return 0}}"),
        ),
        (
            "read by eval",
            format!("console.log(eval('{FALLBACK}(7,8)'));"),
        ),
        ("in a type test", format!("console.log(typeof {FALLBACK});")),
    ]
    .into_iter()
    .map(|(label, code)| (label.to_string(), format!("{source};{code}\n")))
    .collect()
}

fn assert_like_node(rows: &[(String, String)], modes: &[Mode<'_>]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let wrong = node_rows::mismatches(&node, rows, modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const LANES: [Mode<'static>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];

fn holds_the_lock(code: &str) -> bool {
    ["fnObject", FALLBACK, "4294967296 *"]
        .iter()
        .any(|part| code.contains(part))
}

#[test]
fn a_lock_with_a_flattened_fallback_is_removed_in_both_lanes() {
    let rows: Vec<(String, String)> = SAMPLES
        .iter()
        .map(|sample| (sample.to_string(), flattened(sample)))
        .collect();
    for (label, source) in &rows {
        for (lane, transform) in LANES {
            let code = transform(source);
            assert!(!holds_the_lock(&code), "{label} ({lane}):\n{code}");
        }
    }
    assert_like_node(&rows, &LANES);
}

#[test]
fn a_lock_whose_built_ins_are_not_proven_stays_in_the_default_lane() {
    let source = flattened(UNPROVEN);
    assert_eq!(default_lane(&source), source);
    assert!(!holds_the_lock(&unsafe_lane(&source)));
    assert_like_node(&[(UNPROVEN.to_string(), source)], &LANES);
}

#[test]
fn a_lock_on_a_function_that_is_passed_as_a_value_stays_in_the_default_lane() {
    let source = flattened(PASSED_AS_A_VALUE);
    assert_eq!(default_lane(&source), source);
    assert!(!holds_the_lock(&unsafe_lane(&source)));
    assert_like_node(&[(PASSED_AS_A_VALUE.to_string(), source)], &LANES);
}

#[test]
fn a_fallback_that_code_can_see_or_run_keeps_the_lock() {
    let rows = fallback_seen_otherwise();
    for (label, source) in &rows {
        for (lane, transform) in LANES {
            assert_eq!(&transform(source), source, "{label} ({lane})");
        }
    }
    assert_like_node(&rows, &LANES);
}

#[test]
fn a_fallback_read_through_the_global_object_keeps_the_lock() {
    let source = throwing();
    let rows: Vec<(String, String)> = [
        format!("console.log(typeof globalThis['{FALLBACK}']);"),
        "for(var k in globalThis)if(k.indexOf('Imul')>0)console.log(k);".to_string(),
    ]
    .into_iter()
    .map(|code| (code.clone(), format!("{source};{code}\n")))
    .collect();
    assert_like_node(&rows, &LANES[..1]);
    for (label, source) in &rows {
        let code = default_lane(source);
        assert!(code.contains(FALLBACK), "{label}:\n{code}");
    }
}

fn built_ins_replaced() -> Vec<(String, String)> {
    let source = throwing();
    let broken = source.replacen(
        &format!("function {FALLBACK}(opA,opB){{"),
        &format!("function {FALLBACK}(opA,opB){{return 0;"),
        1,
    );
    assert_ne!(broken, source);
    vec![
        (
            "missing".to_string(),
            format!("Math.imul=undefined;{broken}"),
        ),
        (
            "wrong".to_string(),
            format!("Math.imul=function(){{return 1}};{source}"),
        ),
        (
            "through an alias".to_string(),
            format!("var m=Math;m['im'+'ul']=null;{broken}"),
        ),
    ]
}

#[test]
fn a_replaced_built_in_keeps_the_lock_in_both_lanes() {
    let rows = built_ins_replaced();
    for (label, source) in &rows {
        for (lane, transform) in LANES {
            let code = transform(source);
            assert!(holds_the_lock(&code), "{label} ({lane}):\n{code}");
        }
    }
    assert_like_node(&rows, &LANES);
}

#[test]
fn a_stored_number_that_does_not_match_keeps_the_lock() {
    let source = wrong_number(&throwing());
    for (lane, transform) in LANES {
        assert_eq!(transform(&source), source, "{lane}");
    }
}
