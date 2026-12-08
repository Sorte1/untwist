use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const ROWS: &str = include_str!("data/simple_array_base_rows.txt");
const PREFIXES: [&str; 2] = ["dec-", "keep-"];
const UNSAFE_WITNESSES: [&str; 3] = [
    "keep-base-deleted-method",
    "keep-global-key-junk",
    "keep-global-key-wrapper",
];

fn rows() -> Vec<(String, String)> {
    ROWS.lines()
        .filter_map(|line| line.split_once('|'))
        .map(|(label, program)| (label.to_string(), program.to_string()))
        .collect()
}

fn options(unsafe_transforms: bool) -> Options {
    Options {
        unsafe_transforms,
        unpack: false,
        jsx: false,
        ..Options::default()
    }
}

fn transformed(options: &Options, source: &str) -> String {
    Pipeline::new(options.clone())
        .run(source)
        .code()
        .to_string()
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
fn the_default_lane_inlines_exactly_the_dec_rows() {
    for (label, source) in rows() {
        let code = transformed(&options(false), &source);
        let inlined = !code.contains("var arr");
        assert_eq!(
            inlined,
            label.starts_with("dec-"),
            "{label}: inlined={inlined}:\n{code}"
        );
    }
}

#[test]
fn each_row_runs_like_node_in_both_lanes() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs = rows();
    let safe = options(false);
    let unsafe_transforms = options(true);
    let run_safe = |source: &str| transformed(&safe, source);
    let run_unsafe = |source: &str| transformed(&unsafe_transforms, source);
    let modes: [Mode<'_>; 2] = [("default", &run_safe), ("unsafe", &run_unsafe)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    let (wrong, mut witnesses) = node_rows::listed_unsafe_witnesses(wrong, &UNSAFE_WITNESSES);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    witnesses.sort();
    assert_eq!(witnesses, UNSAFE_WITNESSES);
}
