#[path = "common/circular.rs"]
#[allow(dead_code)]
mod circular;

use circular::{lane, rows, runs_like_the_input};
use untwist_testing::node_rows::node_or_skip;

const ROW_COUNT: usize = 35;

fn wrong_rows(unsafe_transforms: bool) -> Vec<&'static str> {
    let Some(node) = node_or_skip() else {
        return Vec::new();
    };
    let rows = rows("");
    assert_eq!(rows.len(), ROW_COUNT);
    rows.into_iter()
        .filter(|(_, source)| !runs_like_the_input(&node, source, unsafe_transforms))
        .map(|(label, _)| label)
        .collect()
}

#[test]
fn a_value_an_importer_may_read_early_behaves_like_the_input_in_the_default_lane() {
    assert_eq!(wrong_rows(false), Vec::<&str>::new());
}

#[test]
fn a_value_an_importer_may_read_early_behaves_like_the_input_under_unsafe() {
    assert_eq!(wrong_rows(true), Vec::<&str>::new());
}

#[test]
fn an_object_no_importer_can_read_early_is_still_inlined_under_unsafe() {
    for (label, source) in [
        (
            "only a node built-in is imported",
            "const table = { one: \"first\" };\nexport function show(x) { return table.one + x; }\nconsole.log(show(path.sep));\nimport path from \"node:path\";\n",
        ),
        (
            "the reader is not exported",
            "const table = { one: \"first\" };\nfunction inner(x) { return table.one + x; }\nexport function show(x) { return x; }\nconsole.log(show(inner(other)));\nimport { other } from \"./partner.mjs\";\n",
        ),
        (
            "the object is a local of the exported function",
            "export function show(x) { const table = { one: \"first\" }; return [x].map((y) => table.one + y)[0]; }\nconsole.log(show(1), other);\nimport { other } from \"./partner.mjs\";\n",
        ),
        (
            "nothing is imported",
            "const table = { one: \"first\" };\nexport function show(x) { return table.one + x; }\nconsole.log(show(1));\n",
        ),
    ] {
        let code = lane(source, true);
        assert!(!code.contains("table"), "{label}\n{code}");
    }
}
