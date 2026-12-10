use untwist::{Options, Pipeline};
use untwist_testing::js_files_in;
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const KEYED_UNSAFE_CLEAN: [&str; 6] = [
    "medium--functions-1.js",
    "medium--greeting-1.js",
    "medium--numbers-1.js",
    "medium--objects-1.js",
    "medium--strings-1.js",
    "hard--greeting-1.js",
];

const KEY_IN_ERROR_TEXT: [&str; 2] = ["medium--mixed-1.js", "hard--numbers-1.js"];

const DECODER: &str = "% 95";

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn default_lane(source: &str) -> String {
    lane(source, false)
}

fn unsafe_lane(source: &str) -> String {
    lane(source, true)
}

fn keyed_fixtures() -> Vec<(String, String)> {
    js_files_in("fixtures/afterpack")
        .into_iter()
        .filter(|(label, _)| KEYED_UNSAFE_CLEAN.iter().any(|name| label.ends_with(name)))
        .collect()
}

fn greeting() -> String {
    keyed_fixtures()
        .into_iter()
        .find(|(label, _)| label.ends_with("medium--greeting-1.js"))
        .map(|(_, source)| source)
        .expect("medium greeting fixture")
}

#[test]
fn keyed_decoders_decode_in_the_unsafe_lane() {
    let fixtures = keyed_fixtures();
    assert_eq!(fixtures.len(), KEYED_UNSAFE_CLEAN.len());
    for (label, source) in &fixtures {
        let code = unsafe_lane(source);
        assert!(!code.contains(DECODER), "{label}\n{code}");
        assert!(!code.contains("(globalThis)"), "{label}\n{code}");
    }
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, &fixtures, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_wrapper_that_takes_arguments_or_runs_more_keeps_the_decoders() {
    let source = greeting();
    let tail = source
        .trim_end()
        .strip_suffix(";")
        .unwrap_or(source.trim_end());
    let called = tail
        .strip_suffix("})()")
        .map(|head| format!("{head}}})(1);"))
        .expect("the program ends in a wrapper call");
    let more = tail
        .strip_suffix("})()")
        .map(|head| format!("{head};console.log(\"after\")}})();"))
        .expect("the program ends in a wrapper call");
    for (label, variant) in [("wrapper-argument.js", called), ("wrapper-more.js", more)] {
        let code = unsafe_lane(&variant);
        assert!(code.contains(DECODER), "{label}\n{code}");
        let Some(node) = node_or_skip() else {
            return;
        };
        let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
        let rows = [(label.to_string(), variant)];
        let wrong = node_rows::mismatches(&node, &rows, &runs);
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}

#[test]
fn a_key_read_in_a_callee_the_engine_prints_decodes_once_the_callee_is_proven() {
    let fixtures: Vec<_> = js_files_in("fixtures/afterpack")
        .into_iter()
        .filter(|(label, _)| KEY_IN_ERROR_TEXT.iter().any(|name| label.ends_with(name)))
        .collect();
    assert_eq!(fixtures.len(), KEY_IN_ERROR_TEXT.len());
    for (label, source) in &fixtures {
        assert!(!unsafe_lane(source).contains(DECODER), "{label}");
    }
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, &fixtures, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
