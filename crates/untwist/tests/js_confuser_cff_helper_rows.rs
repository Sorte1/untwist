use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const WRITTEN: &str =
    include_str!("../../../fixtures/js-confuser-decode/kept-cff-strings-written.js");
const WRITE: &str = "__p_RW41_strings=__p_RW41_strings.split(\"\").reverse().join(\"\");";
const SEQUENCE: &str = "var __p_xLjO_cff_sequence=";
const STRINGS: &str = ",__p_RW41_strings=";
const DATA_END: &str = "\";function __p_rztU_cff_xor";
const EARLY: &str = include_str!("../../../fixtures/js-confuser-decode/kept-cff-early-strings.js");
const EARLY_CALL: &str = "try{console.log(user())}catch(e){console.log(e.constructor.name)}";

fn replaced(source: &str, from: &str, to: &str) -> String {
    assert!(source.contains(from), "{from}");
    source.replacen(from, to, 1)
}

fn unwritten() -> String {
    replaced(WRITTEN, WRITE, "")
}

fn edited(source: &str) -> String {
    replaced(source, ";var ks=", ";let ks=")
}

fn first(source: &str, declarator: &str) -> String {
    replaced(
        source,
        SEQUENCE,
        &format!("var {declarator},{}", &SEQUENCE[4..]),
    )
}

fn between(source: &str, declarator: &str) -> String {
    replaced(source, STRINGS, &format!(",{declarator}{STRINGS}"))
}

fn last(declarator: &str) -> String {
    replaced(
        &unwritten(),
        DATA_END,
        &format!("\",{declarator}{}", &DATA_END[1..]),
    )
}

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn assert_prints_the_same(programs: &[(&str, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs: Vec<(String, String)> = programs
        .iter()
        .map(|(label, source)| (label.to_string(), source.clone()))
        .collect();
    let default = |source: &str| lane(source, false);
    let unsafe_ = |source: &str| lane(source, true);
    let modes: [Mode<'_>; 2] = [("default", &default), ("unsafe", &unsafe_)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_string_table_of_an_edited_xor_helper_stays() {
    assert_prints_the_same(&[
        ("a let in the helper", edited(WRITTEN)),
        (
            "a bare number in the helper",
            replaced(WRITTEN, "{for(var result", "{0;for(var result"),
        ),
        ("a table nobody writes", edited(&unwritten())),
    ]);
}

#[test]
fn a_declarator_beside_the_helper_data_still_runs() {
    let logs = "logged=console.log(\"beside\")";
    assert_prints_the_same(&[
        ("in front", first(&unwritten(), logs)),
        ("between", between(&unwritten(), logs)),
        ("behind", last(logs)),
    ]);
}

#[test]
fn a_machine_that_runs_in_front_of_its_data_in_one_declaration_still_throws() {
    let source = replaced(EARLY, EARLY_CALL, "");
    let early = format!("early=(function(){{{EARLY_CALL}}})()");
    assert_prints_the_same(&[
        ("in front of both", first(&source, &early)),
        ("in front of the strings", between(&source, &early)),
    ]);
}

#[test]
fn a_declarator_beside_the_helper_data_stays_without_the_machine() {
    let source = last("count=5");
    for unsafe_transforms in [false, true] {
        let code = lane(&source, unsafe_transforms);
        assert!(!code.contains("_cff_"), "{code}");
        assert!(!code.contains("_strings"), "{code}");
        assert!(unsafe_transforms || code.contains("count = 5"), "{code}");
    }
}
