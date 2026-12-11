use untwist::{Options, Pipeline, PANICKED, UNPACK_PANICKED};
use untwist_eval::decode::{audit_held_units_for_tests, held_replays_for_tests};
use untwist_eval::test_hooks::keep_units_from_steps;
use untwist_testing::js_files_in;

const STRIDE: usize = 7;

fn audited_inputs() -> Vec<(String, String)> {
    let mut inputs = js_files_in("fixtures/obfuscated");
    inputs.extend(js_files_in("fixtures/closure"));
    for dir in [
        "fixtures/obfuscator-io",
        "fixtures/self-defending",
        "fixtures/js-confuser",
    ] {
        inputs.extend(js_files_in(dir).into_iter().step_by(STRIDE));
    }
    inputs
}

#[test]
fn every_held_unit_replays_what_a_fresh_decode_gives() {
    audit_held_units_for_tests(true);
    keep_units_from_steps(Some(0));
    let inputs = audited_inputs();
    assert!(inputs.len() > 100, "{}", inputs.len());
    let before = held_replays_for_tests();
    for (name, source) in &inputs {
        let out = Pipeline::new(Options::default()).run(source);
        let panicked = out
            .notes
            .iter()
            .any(|note| [PANICKED, UNPACK_PANICKED].contains(&note.message.as_str()));
        assert!(!panicked, "{name}");
    }
    keep_units_from_steps(None);
    audit_held_units_for_tests(false);
    assert!(held_replays_for_tests() > before);
}
