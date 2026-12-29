use std::path::Path;

use untwist::{Options, Pipeline, INTEGRITY_TEXT_CHANGED};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const TARGET: &str = "function T(n){return n+(!0)}";
const LOOP_START: &str = "var guests=";
const HASH_CONSTANTS: [&str; 2] = ["1103547991", "0x41c6ce57"];
const HASH_FUNCTION: &str =
    "function hash(s){var h=7;for(var i=0;i<s.length;i++)h=h*31+s.charCodeAt(i)|0;return h}";

fn run(source: &str, unsafe_transforms: bool) -> (String, bool) {
    let out = Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source);
    let passed = out
        .notes
        .iter()
        .any(|note| note.message == INTEGRITY_TEXT_CHANGED);
    (out.code().to_string(), passed)
}

fn default_lane(source: &str) -> String {
    run(source, false).0
}

fn unsafe_lane(source: &str) -> String {
    run(source, true).0
}

const LANES: [Mode<'static>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];

fn plain_target() -> String {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/js_confuser_locks/plain-target.js");
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn with(code: &str) -> (String, String) {
    let source = plain_target();
    assert_eq!(source.matches(TARGET).count(), 1);
    assert_eq!(source.matches(LOOP_START).count(), 1);
    let changed = source.replacen(LOOP_START, &format!("{code}{LOOP_START}"), 1);
    (code.to_string(), changed)
}

fn assert_like_node(rows: &[(String, String)], modes: &[Mode<'_>]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let wrong = node_rows::mismatches(&node, rows, modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn copies() -> [String; 3] {
    [
        format!("var note='{TARGET}';"),
        format!("var note=`{TARGET}`;"),
        format!("var note=String({TARGET});"),
    ]
}

#[test]
fn a_copy_of_the_checked_text_does_not_stand_for_the_checked_function() {
    let uses = [
        "console.log(typeof note,[1,2].map(greet).join());",
        "console.log(typeof note,Object.keys(greet).length);",
    ];
    let rows: Vec<(String, String)> = copies()
        .iter()
        .flat_map(|copy| uses.map(|used| with(&format!("{copy}{used}"))))
        .collect();
    assert_like_node(&rows, &LANES);
}

#[test]
fn a_copy_of_the_checked_text_beside_a_cache_key_named_again_prints_like_the_input() {
    let rows: Vec<(String, String)> = copies()
        .iter()
        .map(|copy| with(&format!("{copy}console.log(typeof note,'kQ7xZa'.length);")))
        .collect();
    assert_like_node(&rows, &LANES);
}

#[test]
fn a_cache_key_named_a_third_time_keeps_the_lock_in_both_lanes() {
    let rows = [
        with("console.log(typeof greet.kQ7xZa);greet(1);console.log(typeof greet.kQ7xZa);"),
        with("greet(1);console.log(Object.keys(greet).indexOf('kQ7xZa'));"),
    ];
    assert_like_node(&rows, &LANES);
}

#[test]
fn a_method_called_on_the_guarded_function_keeps_the_lock_in_the_default_lane() {
    let rows = [
        with("greet(1);console.log(Object.keys(greet.valueOf()).length);"),
        with("Function.prototype.leak=function(){return Object.keys(this).length};greet(1);console.log(greet.leak());"),
    ];
    assert_like_node(&rows, &LANES[..1]);
}

#[test]
fn a_copy_of_the_text_beside_a_check_of_another_make_prints_like_the_input() {
    let checked = "function f(){return 0x10+(!0)}";
    let hash = checked
        .encode_utf16()
        .fold(7i32, |h, unit| h.wrapping_mul(31).wrapping_add(unit.into()));
    let rows: Vec<(String, String)> = [
        String::new(),
        format!("var note='{checked}';console.log(note);"),
        format!("console.log(`{checked}`);"),
    ]
    .into_iter()
    .map(|copy| {
        let source = format!(
            "{HASH_FUNCTION}{checked}{copy}if(hash(f.toString())!=={hash})console.log('changed');console.log(f());"
        );
        (copy, source)
    })
    .collect();
    assert_like_node(&rows, &LANES);
}

#[test]
fn a_lock_without_other_uses_is_removed_and_a_kept_one_passes_the_input_through() {
    let (_, called) = with("");
    let (_, used) = with("console.log([1,2].map(greet).join());");
    for unsafe_transforms in [false, true] {
        let (code, passed) = run(&called, unsafe_transforms);
        assert!(
            !passed && HASH_CONSTANTS.iter().all(|part| !code.contains(part)),
            "{code}"
        );
    }
    let (code, passed) = run(&used, false);
    assert!(passed && code == used);
}
