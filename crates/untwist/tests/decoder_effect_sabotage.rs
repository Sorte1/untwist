#[path = "common/decoder_effects.rs"]
mod decoder_effects;

use decoder_effects::{default_lane, effect_rows, endless_rows, keeps_the_rotator};
use untwist_deobfuscate::mutants::trust_uncalled_rotations_for_tests;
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
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows: Vec<(String, String)> = effect_rows()
        .into_iter()
        .filter(|(label, _)| label != KEPT_BY_ITS_CALL)
        .collect();
    let modes: [Mode<'_>; 1] = [("mutant", &default_lane)];
    let wrong = node_rows::mismatches(&node, &rows, &modes);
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
