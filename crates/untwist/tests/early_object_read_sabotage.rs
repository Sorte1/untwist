#[path = "common/circular.rs"]
#[allow(dead_code)]
mod circular;

use circular::{rows, runs_like_the_input};
use untwist_deobfuscate::mutants::trust_reads_by_importers_for_tests;
use untwist_testing::node_rows::node_or_skip;

#[test]
fn every_row_the_guard_repairs_diverges_once_reads_by_importers_are_trusted() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let repaired = rows("wrong-");
    assert!(repaired.len() >= 20, "found {} rows", repaired.len());
    trust_reads_by_importers_for_tests(true);
    let survivors: Vec<&str> = repaired
        .iter()
        .filter(|(_, source)| runs_like_the_input(&node, source, true))
        .map(|(label, _)| *label)
        .collect();
    trust_reads_by_importers_for_tests(false);
    assert_eq!(survivors, Vec::<&str>::new());
}
