use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const ROWS: &str = include_str!("data/local_undefined_rows.txt");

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

fn labels_where(prefix: &str, is_kept: bool) -> Vec<String> {
    let lanes = [false, true];
    rows(prefix)
        .into_iter()
        .flat_map(|(label, source)| lanes.map(|lane| (label.clone(), source.clone(), lane)))
        .filter(|(_, source, unsafe_lane)| {
            lane(source, *unsafe_lane).contains("function A") == is_kept
        })
        .map(|(label, _, unsafe_lane)| format!("{label} (unsafe: {unsafe_lane})"))
        .collect()
}

#[test]
fn a_decoder_whose_gate_compares_with_a_local_undefined_is_kept() {
    let decoded = labels_where("kept-", false);
    assert!(decoded.is_empty(), "{decoded:#?}");
}

#[test]
fn a_decoder_whose_gate_compares_with_the_global_undefined_decodes() {
    let kept = labels_where("decodes-", true);
    assert!(kept.is_empty(), "{kept:#?}");
}

#[test]
fn a_program_that_binds_undefined_prints_what_it_printed() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let default_lane = |source: &str| lane(source, false);
    let unsafe_lane = |source: &str| lane(source, true);
    let in_both: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, &rows(""), &in_both);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
