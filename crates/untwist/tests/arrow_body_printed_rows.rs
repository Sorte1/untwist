use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        unpack: false,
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

fn caught(line: &str) -> String {
    format!("try {{ {line} }} catch (e) {{ console.log(e.message); }}")
}

const QUOTED: [&str; 14] = [
    "console.log([...((p, q) => (p = 5, q = p))()]);",
    "console.log([1, ...((p) => (p = 2, p.x))()]);",
    "for (const x of ((p, q) => (p = 5, q = p))()) console.log(x);",
    "const [a] = ((p, q) => (p = 5, q = p))(); console.log(a);",
    "console.log(...((p, q) => (q = p, p))());",
    "((p, q) => (p = Math.x, q = p))()();",
    "new (((p, q) => (p = Math.x, q = p))())();",
    "const { a } = ((p, q) => (p = Math.x, q = p))(); console.log(a);",
    "let a; ({ a } = ((p, q) => (p = Math.x, q = p))()); console.log(a);",
    "let a; [a] = ((p, q) => (p = Math.x, q = p))(); console.log(a);",
    "(({ a }) => a)(((p, q) => (p = Math.x, q = p))());",
    "const f = ({ a } = ((p, q) => (p = Math.x, q = p))()) => a; f();",
    "((p, q) => (p = Math.x, q = p))()``;",
    "((p, q) => (p = Math, q = p))().x();",
];

#[test]
fn an_arrow_called_where_its_result_is_quoted_keeps_its_expression_body() {
    for line in QUOTED {
        let code = default_lane(&caught(line));
        assert!(
            !code.contains("return") || line.starts_with("(({ a })"),
            "{line}\n{code}"
        );
    }
}

#[test]
fn an_arrow_called_where_its_result_is_quoted_prints_the_same_message() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows: Vec<(String, String)> = QUOTED
        .iter()
        .enumerate()
        .map(|(index, line)| (format!("quoted-{index}.js"), caught(line)))
        .collect();
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_arrow_called_elsewhere_still_gets_a_block_body() {
    let code = default_lane("const v = ((p, q) => (p = 5, q = p))(); console.log(v);");
    assert!(code.contains("return"), "{code}");
}
