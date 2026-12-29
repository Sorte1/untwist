#[path = "common/decoder_effects.rs"]
mod decoder_effects;

use decoder_effects::{
    builtin_effect_rows, default_lane, effect_rows, endless_rows, keeps_the_rotator,
    skipped_miss_rows, skipped_term_rows, skipped_write_only_memo_rows, unsafe_lane,
    NEEDS_THE_BUILT_IN_PREMISE,
};
use untwist_deobfuscate::mutants::trust_uncalled_rotations_for_tests;
use untwist_eval::mutants::{trust_miss_path_callees_for_tests, trust_skipped_terms_for_tests};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const KEPT_BY_ITS_CALL: &str = "used";
const KEPT_BY_THE_SEAL: &str = "decoder set after the rotator";

#[test]
fn every_effect_row_loses_its_effect_when_an_uncalled_rotation_is_trusted() {
    trust_uncalled_rotations_for_tests(true);
    let kept: Vec<&str> = endless_rows()
        .into_iter()
        .filter(|(label, _)| *label != KEPT_BY_THE_SEAL)
        .filter(|(_, source)| keeps_the_rotator(&default_lane(source)))
        .map(|(label, _)| label)
        .collect();
    assert!(kept.is_empty(), "{kept:?}");
    let rows = effect_rows()
        .into_iter()
        .filter(|(label, _)| label != KEPT_BY_ITS_CALL)
        .collect();
    assert_every_row_diverges(rows, ("mutant", &default_lane));
}

#[test]
fn every_effect_row_loses_its_effect_under_unsafe_when_an_uncalled_rotation_is_trusted() {
    trust_uncalled_rotations_for_tests(true);
    let rows = effect_rows()
        .into_iter()
        .filter(|(label, _)| label != KEPT_BY_ITS_CALL)
        .filter(|(label, _)| !NEEDS_THE_BUILT_IN_PREMISE.contains(&label.as_str()))
        .chain(builtin_effect_rows())
        .collect();
    assert_every_row_diverges(rows, ("unsafe mutant", &unsafe_lane));
}

#[test]
fn every_skipped_term_row_loses_its_effect_when_skipped_terms_are_trusted() {
    trust_skipped_terms_for_tests(true);
    assert_every_row_diverges(skipped_term_rows(), ("unsafe mutant", &unsafe_lane));
}

#[test]
fn a_row_whose_memo_is_never_read_loses_its_effect_when_skipped_terms_are_trusted() {
    trust_skipped_terms_for_tests(true);
    let rows = skipped_write_only_memo_rows()
        .into_iter()
        .filter(|(label, _)| !label.contains("code text"))
        .collect();
    assert_every_row_diverges(rows, ("unsafe mutant", &unsafe_lane));
}

#[test]
fn every_joined_key_row_loses_its_effect_when_the_callees_of_a_miss_are_trusted() {
    trust_miss_path_callees_for_tests(true);
    let rows = skipped_miss_rows()
        .into_iter()
        .filter(|(label, _)| label.contains("joined key"))
        .collect();
    assert_every_row_diverges(rows, ("unsafe mutant", &unsafe_lane));
}

fn assert_every_row_diverges(rows: Vec<(String, String)>, mode: Mode<'_>) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let wrong = node_rows::mismatches(&node, &rows, &[mode]);
    let same: Vec<&String> = rows
        .iter()
        .map(|(label, _)| label)
        .filter(|label| {
            !wrong
                .iter()
                .any(|line| line.starts_with(&format!("{label} (")))
        })
        .collect();
    assert!(same.is_empty(), "{same:?}");
}
