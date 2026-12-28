#[path = "common/decoder_effects.rs"]
mod decoder_effects;

use decoder_effects::{
    builtin_effect_rows, default_lane, effect_rows, endless_rows, keeps_the_rotator, second_unit,
    unit, unsafe_lane, ARRAY, END, LOG, NEEDS_THE_BUILT_IN_PREMISE, ROTATOR,
};
use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const BESIDE_A_PROTECTION: &str = include_str!("data/uncalled_rotator_beside_protection.txt");

fn ordinary_rows() -> [(&'static str, String); 9] {
    [
        ("plain", format!("{}{END}", unit(""))),
        ("code before", format!("console.log('start');\n{}{END}", unit(""))),
        ("import before", format!("import x from 'node:fs';\n{}{END}", unit(""))),
        ("in a wrapper", format!("(function(){{{}{END}}})();\n", unit(""))),
        (
            "in a function",
            format!("function f(){{{}return 1}}\nf();f();{END}", unit("")),
        ),
        ("dead alias", format!("{}var z=L;\n{END}", unit(""))),
        ("two units", format!("{}{}{END}", unit(""), second_unit(""))),
        (
            "call in a dead branch",
            format!("{}if(false){{console.log(L(0));}}\n{END}", unit("")),
        ),
        (
            "built-in replaced later",
            format!("{}String.prototype.charCodeAt=function(){{return 1;}};\nconsole.log('a'.charCodeAt(0));\n", unit("")),
        ),
    ]
}

fn live_call_rows() -> Vec<(String, String)> {
    let calls = "console.log(L(2));\n";
    effect_rows()
        .into_iter()
        .chain(builtin_effect_rows())
        .filter(|(_, source)| source.contains(ROTATOR) && !source.contains("(B,6)"))
        .map(|(label, source)| {
            let called = source.replacen(ARRAY, &format!("{ARRAY}{calls}"), 1);
            (label, called)
        })
        .collect()
}

fn assert_like_node(rows: &[(String, String)], mode: Mode<'_>) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let wrong = node_rows::mismatches(&node, rows, &[mode]);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_effect_of_a_decoder_only_its_rotator_calls_is_kept() {
    assert_like_node(&effect_rows(), ("default", &default_lane));
    assert_like_node(&builtin_effect_rows(), ("default", &default_lane));
}

#[test]
fn an_effect_of_a_decoder_only_its_rotator_calls_is_kept_under_unsafe() {
    let rows: Vec<(String, String)> = effect_rows()
        .into_iter()
        .filter(|(label, _)| !NEEDS_THE_BUILT_IN_PREMISE.contains(&label.as_str()))
        .chain(builtin_effect_rows())
        .collect();
    assert_like_node(&rows, ("unsafe", &unsafe_lane));
}

#[test]
fn an_effect_of_a_decoder_live_code_calls_is_kept_in_both_lanes() {
    assert_like_node(&live_call_rows(), ("default", &default_lane));
    let rows: Vec<(String, String)> = live_call_rows()
        .into_iter()
        .filter(|(label, _)| !NEEDS_THE_BUILT_IN_PREMISE.contains(&label.as_str()))
        .collect();
    assert_like_node(&rows, ("unsafe", &unsafe_lane));
}

#[test]
fn a_rotator_that_never_ends_is_removed_under_unsafe() {
    let (label, source) = &endless_rows()[0];
    let code = unsafe_lane(source);
    assert!(!keeps_the_rotator(&code), "{label}: {code}");
}

#[test]
fn ordinary_machinery_no_call_uses_is_still_removed_under_unsafe() {
    let kept: Vec<&str> = ordinary_rows()
        .into_iter()
        .filter(|(_, source)| keeps_the_rotator(&unsafe_lane(source)))
        .map(|(label, _)| label)
        .collect();
    assert!(kept.is_empty(), "{kept:?}");
}

#[test]
fn a_rotator_that_never_ends_is_kept() {
    let lost: Vec<&str> = endless_rows()
        .into_iter()
        .filter(|(_, source)| !keeps_the_rotator(&default_lane(source)))
        .map(|(label, _)| label)
        .collect();
    assert!(lost.is_empty(), "{lost:?}");
}

#[test]
fn a_kept_rotator_is_named_in_a_note() {
    for source in [format!("{}{END}", unit(LOG)), endless_rows()[0].1.clone()] {
        let out = Pipeline::new(Options::default()).run(&source);
        let noted = out
            .notes
            .iter()
            .any(|note| note.message == untwist_deobfuscate::notes::ROTATION_NOT_QUIET);
        assert!(noted, "{:?}", out.notes);
    }
}

#[test]
fn ordinary_machinery_no_call_uses_is_still_removed() {
    let kept: Vec<(&str, String)> = ordinary_rows()
        .into_iter()
        .map(|(label, source)| (label, default_lane(&source)))
        .filter(|(_, code)| keeps_the_rotator(code))
        .collect();
    assert!(kept.is_empty(), "{kept:#?}");
}

#[test]
fn a_built_in_another_script_replaces_keeps_the_rotator() {
    let patch = "parseInt=function(x){console.log('pi',x);return +x[0];};\n";
    let source = format!("{}{END}", unit(""));
    let codes = Pipeline::new(Options::default())
        .run_many(&[patch, source.as_str()])
        .codes;
    assert!(keeps_the_rotator(&codes[1]), "{}", codes[1]);
}

#[test]
fn a_rotator_freed_of_a_nested_protection_still_leaves_with_the_protection_beside_it() {
    assert_eq!(
        default_lane(BESIDE_A_PROTECTION).trim(),
        "console.log(\"\");"
    );
}
