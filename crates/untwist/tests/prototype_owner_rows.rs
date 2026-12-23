use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const ROWS: &str = include_str!("data/prototype_owner_rows.txt");

const HOST: &str = "globalThis.document = { defaultView: globalThis };\n";

fn programs() -> Vec<(String, String)> {
    ROWS.lines()
        .map(|line| line.split_once('\t').unwrap())
        .map(|(label, program)| (label.to_string(), format!("{HOST}{program}")))
        .collect()
}

fn run_beside_the_host(source: &str) -> String {
    let program = source.strip_prefix(HOST).unwrap();
    let output = Pipeline::new(Options::default()).run(program);
    format!("{HOST}{}", output.code())
}

#[test]
fn a_method_replaced_through_any_prototype_owner_is_the_one_that_runs() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let default = |source: &str| run_beside_the_host(source);
    let lanes: [Mode<'_>; 1] = [("default", &default)];
    let wrong = node_rows::mismatches(&node, &programs(), &lanes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_calls_still_fold_when_nothing_is_replaced() {
    let program =
        "const w = document.defaultView; console.log(w.Object.keys({}).length, \"a\".concat(\"b\"));";
    let output = Pipeline::new(Options::default()).run(program);
    assert!(!output.code().contains("concat"), "{}", output.code());
}

#[test]
fn a_call_on_an_unknown_owner_that_is_returned_keeps_the_calls_beside_an_unknown_key_write() {
    let call = "console.log(\"a\".concat(\"b\"));";
    let owner = "function p(w) { return w.Object.keys(w); }";
    let folds = |source: String| {
        let output = Pipeline::new(Options::default()).run(&source);
        !output.code().contains(".concat(")
    };
    assert!(folds(format!("{owner} {call}")));
    assert!(folds(format!("o[k] = v; {call}")));
    assert!(!folds(format!("o[k] = v; {owner} {call}")));
}
