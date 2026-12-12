use untwist::{Options, Pipeline, PANICKED, UNPACK_PANICKED};
use untwist_jsx::audit_jsx_for_tests;
use untwist_testing::js_files_in;

const STRIDE: usize = 23;

fn audited_inputs() -> Vec<(String, String)> {
    let mut inputs = Vec::new();
    for dir in [
        "fixtures/jsx",
        "fixtures/obfuscated",
        "fixtures/libraries",
        "fixtures/modern",
        "fixtures/bundle-matrix",
        "fixtures/webpack-variants",
        "fixtures/obfuscator-relayer",
        "fixtures/rollup-commonjs",
        "fixtures/js-confuser-decode",
        "fixtures/real-world",
    ] {
        inputs.extend(js_files_in(dir));
    }
    for dir in [
        "fixtures/behaviour",
        "fixtures/obfuscator-io",
        "fixtures/self-defending",
        "fixtures/js-confuser",
    ] {
        inputs.extend(js_files_in(dir).into_iter().step_by(STRIDE));
    }
    inputs
}

#[test]
fn every_gated_jsx_stage_would_have_made_no_change_and_no_note() {
    audit_jsx_for_tests(true);
    let inputs = audited_inputs();
    assert!(inputs.len() > 100, "{}", inputs.len());
    let options = Options {
        unsafe_transforms: true,
        ..Options::default()
    };
    for (name, source) in &inputs {
        let out = Pipeline::new(options.clone()).run(source);
        let panicked = out
            .notes
            .iter()
            .any(|note| [PANICKED, UNPACK_PANICKED].contains(&note.message.as_str()));
        assert!(!panicked, "{name}");
    }
    audit_jsx_for_tests(false);
}
