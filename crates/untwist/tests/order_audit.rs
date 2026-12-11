use untwist::{Options, Pipeline, PANICKED, UNPACK_PANICKED};
use untwist_deobfuscate::init_order::{audit_orders_for_tests, order_reuses_for_tests};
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
fn every_reused_init_order_equals_a_fresh_scan() {
    audit_orders_for_tests(true);
    let inputs = audited_inputs();
    assert!(inputs.len() > 100, "{}", inputs.len());
    let before = order_reuses_for_tests();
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
    assert!(order_reuses_for_tests() > before);
    audit_orders_for_tests(false);
}
