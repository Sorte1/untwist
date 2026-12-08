use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const ROWS: &str = include_str!("data/numeric_dispatch_rows.txt");
const PREFIXES: [&str; 2] = ["flat-", "keep-"];

fn rows() -> Vec<(String, String)> {
    ROWS.lines()
        .filter_map(|line| line.split_once('|'))
        .map(|(label, program)| (label.to_string(), program.to_string()))
        .collect()
}

fn run(unsafe_transforms: bool, source: &str) -> String {
    let options = Options {
        unsafe_transforms,
        ..Options::default()
    };
    Pipeline::new(options).run(source).code().to_string()
}

#[test]
fn every_row_has_a_known_prefix() {
    for (label, _) in rows() {
        assert!(
            PREFIXES.iter().any(|prefix| label.starts_with(prefix)),
            "unexpected row label {label}"
        );
    }
}

#[test]
fn a_numeric_dispatcher_is_flattened_only_when_its_labels_match_the_order() {
    for (label, source) in rows() {
        let code = run(false, &source);
        let flattened = !code.contains("switch");
        assert_eq!(
            flattened,
            label.starts_with("flat-"),
            "{label}: flattened={flattened}:\n{code}"
        );
    }
}

#[test]
fn each_row_prints_what_node_prints_in_both_lanes() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let safe = |source: &str| run(false, source);
    let unsafe_lane = |source: &str| run(true, source);
    let modes: [Mode<'_>; 2] = [("default", &safe), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, &rows(), &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
