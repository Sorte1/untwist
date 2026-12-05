use untwist::{Options, Pipeline, PANICKED, UNPACK_PANICKED};
use untwist_core::pass::skip::audit_skips_for_tests;
use untwist_testing::js_files_in;

const STRIDE: usize = 23;

fn audited_inputs() -> Vec<(String, String)> {
    let mut inputs = js_files_in("fixtures/obfuscated");
    inputs.extend(
        js_files_in("fixtures/obfuscator-io")
            .into_iter()
            .step_by(STRIDE),
    );
    inputs.extend(
        js_files_in("fixtures/self-defending")
            .into_iter()
            .step_by(STRIDE),
    );
    inputs
}

#[test]
fn every_skip_and_every_edit_between_traversals_pass_the_skip_audit() {
    audit_skips_for_tests(true);
    let inputs = audited_inputs();
    assert!(inputs.len() > 50, "{}", inputs.len());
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
    audit_skips_for_tests(false);
}
