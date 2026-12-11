use untwist::{Options, Pipeline, PANICKED, UNPACK_PANICKED};
use untwist_core::pass::memo::{audit_memos_for_tests, hits_for_tests};
use untwist_testing::js_files_in;

const STRIDE: usize = 23;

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
fn every_recalled_scan_equals_a_fresh_scan_of_an_unchanged_program() {
    audit_memos_for_tests(true);
    let inputs = audited_inputs();
    assert!(inputs.len() > 100, "{}", inputs.len());
    let before = hits_for_tests();
    for unsafe_transforms in [false, true] {
        let options = Options {
            unsafe_transforms,
            ..Options::default()
        };
        for (name, source) in &inputs {
            let out = Pipeline::new(options.clone()).run(source);
            let panicked = out
                .notes
                .iter()
                .any(|note| [PANICKED, UNPACK_PANICKED].contains(&note.message.as_str()));
            assert!(!panicked, "{name} (unsafe {unsafe_transforms})");
        }
    }
    assert!(hits_for_tests() > before);
    audit_memos_for_tests(false);
}
