use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const SELF_TEXT: &str = include_str!("data/self_text_rows.txt");
const WRAPPER_ARGUMENTS: &str = include_str!("data/wrapper_dead_zone_rows.txt");
const COERCED: &str = "wrapper-argument-coerced-";

fn transformed(options: &Options, source: &str) -> String {
    Pipeline::new(options.clone())
        .run(source)
        .code()
        .to_string()
}

fn rows(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| line.split_once('|'))
        .map(|(label, program)| (label.to_string(), program.to_string()))
        .collect()
}

fn lane(unsafe_transforms: bool, commonjs_goal: bool) -> Options {
    Options {
        unsafe_transforms,
        commonjs_goal,
        ..Options::default()
    }
}

fn wrong_in_both_lanes(programs: &[(String, String)]) -> Vec<String> {
    let Some(node) = node_or_skip() else {
        return Vec::new();
    };
    let (safe, unsafe_transforms) = (lane(false, false), lane(true, false));
    let run_safe = |source: &str| transformed(&safe, source);
    let run_unsafe = |source: &str| transformed(&unsafe_transforms, source);
    let modes: [Mode<'_>; 2] = [("default", &run_safe), ("unsafe", &run_unsafe)];
    let mut wrong = node_rows::mismatches(&node, programs, &modes);
    let (safe, unsafe_transforms) = (lane(false, true), lane(true, true));
    let run_safe = |source: &str| transformed(&safe, source);
    let run_unsafe = |source: &str| transformed(&unsafe_transforms, source);
    let modes: [Mode<'_>; 2] = [("default", &run_safe), ("unsafe", &run_unsafe)];
    wrong.extend(node_rows::commonjs_mismatches(&node, programs, &modes));
    wrong
}

#[test]
fn a_function_whose_own_text_reaches_a_pattern_test_prints_what_node_prints() {
    let programs = rows(SELF_TEXT);
    assert_eq!(programs.len(), 18);
    let wrong = wrong_in_both_lanes(&programs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_wrapper_argument_read_in_its_dead_zone_keeps_its_reference_error() {
    let programs: Vec<(String, String)> = rows(WRAPPER_ARGUMENTS)
        .into_iter()
        .filter(|(label, _)| !label.starts_with(COERCED))
        .collect();
    assert_eq!(programs.len(), 7);
    let wrong = wrong_in_both_lanes(&programs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_coerced_wrapper_argument_keeps_its_effects_in_the_default_lane() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs: Vec<(String, String)> = rows(WRAPPER_ARGUMENTS)
        .into_iter()
        .filter(|(label, _)| label.starts_with(COERCED))
        .collect();
    assert_eq!(programs.len(), 2);
    let safe = lane(false, false);
    let run_safe = |source: &str| transformed(&safe, source);
    let modes: [Mode<'_>; 1] = [("default", &run_safe)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
