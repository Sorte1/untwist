#[path = "common/circular.rs"]
#[allow(dead_code)]
mod circular;

use circular::{array_rows, runs_like_the_input};
use untwist_deobfuscate::mutants::trust_legacy_array_imports_for_tests;
use untwist_testing::node_rows::node_or_skip;

#[test]
fn every_array_row_diverges_in_the_default_lane_once_imports_are_trusted() {
    let Some(node) = node_or_skip() else {
        return;
    };
    trust_legacy_array_imports_for_tests(true);
    let survivors: Vec<&str> = array_rows()
        .into_iter()
        .filter(|(_, source)| runs_like_the_input(&node, source, false))
        .map(|(label, _)| label)
        .collect();
    trust_legacy_array_imports_for_tests(false);
    assert_eq!(survivors, Vec::<&str>::new());
}
