use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const ROWS: &str = include_str!("data/decoder_state_name_rows.txt");
const TIMERS_THAT_RUN_TEXT: &str = r#"for(const n of ["setTimeout","setInterval"]){const real=globalThis[n];globalThis[n]=(run,...rest)=>real(typeof run==="string"?()=>(0,eval)(run):run,...rest);}"#;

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

#[test]
fn a_decoder_that_a_text_run_as_code_may_reach_is_kept() {
    let decoded = labels(rows("text-"), |source| !keeps_the_array(source, true));
    assert!(decoded.is_empty(), "{decoded:#?}");
}

#[test]
fn a_text_run_as_code_still_reaches_the_decoder_in_a_script() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let in_a_page = |program: &str| {
        let page = format!("{TIMERS_THAT_RUN_TEXT}{program}");
        node_rows::printed(&node, dir.path(), &page).expect("the program finishes")
    };
    let mut wrong = Vec::new();
    for (label, source) in rows("text-") {
        let before = in_a_page(&source);
        assert!(
            before.ends_with("olleh\ndlrow olleh\nexit 0\n--\n"),
            "{label}: {before}"
        );
        for unsafe_transforms in [false, true] {
            let after = in_a_page(&lane(&source, unsafe_transforms));
            if after != before {
                wrong.push(format!("{label} (unsafe: {unsafe_transforms}): {after}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
