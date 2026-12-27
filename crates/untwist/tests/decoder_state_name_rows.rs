use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const ROWS: &str = include_str!("data/decoder_state_name_rows.txt");

fn rows(prefix: &str) -> Vec<(String, String)> {
    let found: Vec<_> = ROWS
        .lines()
        .filter_map(|line| line.split_once('|'))
        .filter(|(label, _)| label.starts_with(prefix))
        .map(|(label, program)| (label.to_string(), program.to_string()))
        .collect();
    assert!(!found.is_empty(), "no {prefix} rows");
    found
}

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn keeps_the_array(source: &str, unsafe_transforms: bool) -> bool {
    lane(source, unsafe_transforms).contains("function A")
}

fn labels(rows: Vec<(String, String)>, keep: impl Fn(&str) -> bool) -> Vec<String> {
    rows.into_iter()
        .filter(|(_, source)| keep(source))
        .map(|(label, _)| label)
        .collect()
}

#[test]
fn a_decoder_whose_own_state_has_mixed_names_decodes() {
    let left = labels(rows("decodes-"), |source| keeps_the_array(source, true));
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn a_decoder_whose_result_may_depend_on_its_state_is_kept() {
    let decoded = labels(rows("kept-"), |source| !keeps_the_array(source, true));
    assert!(decoded.is_empty(), "{decoded:#?}");
}

#[test]
fn the_default_lane_keeps_every_decoder_with_mixed_names() {
    let decoded = labels(rows(""), |source| !keeps_the_array(source, false));
    assert!(decoded.is_empty(), "{decoded:#?}");
}

#[test]
fn decoders_with_mixed_names_print_what_the_program_prints() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let default_lane = |source: &str| lane(source, false);
    let unsafe_lane = |source: &str| lane(source, true);
    let in_both: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let mut wrong = node_rows::mismatches(&node, &rows("decodes-"), &in_both);
    wrong.extend(node_rows::mismatches(&node, &rows("kept-"), &in_both));
    wrong.extend(node_rows::mismatches(
        &node,
        &rows("premise-"),
        &in_both[..1],
    ));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
