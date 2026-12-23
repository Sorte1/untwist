use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

fn output(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unpack: false,
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

const CONSTRUCTED: [&str; 8] = [
    "new ((a) => (a, 5))(1)",
    "new ((a) => (a, 5))",
    "new ((a, b) => (a.x, b.y, a))(1, 2)",
    "new (async (a) => (a, 5))(1)",
    "new (flag ? (a) => (a, 5) : f)(1)",
    "new (flag && ((a) => (a, 5)))(1)",
    "new (held = (a) => (a, 5))(1)",
    "new ((a) => (a, 5))(1).x",
];

#[test]
fn an_arrow_constructed_with_new_is_quoted_as_it_was() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows: Vec<(String, String)> = CONSTRUCTED
        .iter()
        .map(|expr| {
            (
                (*expr).to_string(),
                format!("var held, flag = Date.now() > 0, f = String;\ntry {{ {expr}; }} catch (e) {{ console.log(e.message); }}"),
            )
        })
        .collect();
    let default_lane = |source: &str| output(source, false);
    let unsafe_lane = |source: &str| output(source, true);
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("--unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_arrow_that_is_only_an_argument_of_new_still_gets_a_block() {
    let code = output("new Promise((a) => (g(a), h(a)));", false);
    assert!(code.contains("g(a);\n"), "{code}");
}
