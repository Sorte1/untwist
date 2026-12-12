use untwist::{Options, Pipeline, PANICKED, UNPACK_PANICKED};
use untwist_rename::library::audit::{audit_shapes_for_tests, shape_checks_for_tests};
use untwist_testing::js_files_in;

const LIBRARIES: [&str; 7] = [
    "fixtures/libraries/babel-helpers",
    "fixtures/libraries/babel-runtime",
    "fixtures/libraries/core-js",
    "fixtures/libraries/regenerator-runtime",
    "fixtures/libraries/swc-helpers",
    "fixtures/libraries/swc-inline",
    "fixtures/libraries/tslib",
];

#[test]
fn every_walked_expanded_loose_key_equals_the_units_own_expanded_shape() {
    audit_shapes_for_tests(true);
    let inputs: Vec<(String, String)> = LIBRARIES.iter().flat_map(|dir| js_files_in(dir)).collect();
    assert!(inputs.len() > 100, "{}", inputs.len());
    let before = shape_checks_for_tests();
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
    assert!(shape_checks_for_tests() > before);
    audit_shapes_for_tests(false);
}
