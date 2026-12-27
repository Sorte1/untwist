#[path = "common/decoder_effects.rs"]
mod decoder_effects;

use decoder_effects::{
    default_lane, effect_rows, endless_rows, keeps_the_rotator, second_unit, unit, END, LOG,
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

#[test]
fn an_effect_of_a_decoder_only_its_rotator_calls_is_kept() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let modes: [Mode<'_>; 1] = [("default", &default_lane)];
    let wrong = node_rows::mismatches(&node, &effect_rows(), &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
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
