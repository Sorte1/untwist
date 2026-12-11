use untwist::{Options, Pipeline, PANICKED, UNPACK_PANICKED};
use untwist_core::semantic::builtins::audit_scans_for_tests;
use untwist_testing::js_files_in;

const STRIDE: usize = 23;

fn audited_inputs() -> Vec<(String, String)> {
    let mut inputs = js_files_in("fixtures/obfuscated");
    inputs.extend(js_files_in("fixtures/closure"));
    inputs.extend(js_files_in("fixtures/builtin-replaced"));
    for dir in [
        "fixtures/obfuscator-io",
        "fixtures/self-defending",
        "fixtures/js-confuser",
        "fixtures/behaviour",
        "fixtures/real-world",
        "fixtures/libraries",
    ] {
        inputs.extend(js_files_in(dir).into_iter().step_by(STRIDE));
    }
    inputs
}

#[test]
fn every_lazy_builtins_scan_equals_the_full_fact_scan() {
    audit_scans_for_tests(true);
    let inputs = audited_inputs();
    assert!(inputs.len() > 100, "{}", inputs.len());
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
    audit_scans_for_tests(false);
}
