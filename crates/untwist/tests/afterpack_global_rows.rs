use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const OPAQUE: &str = "var P = 0; var K = +globalThis.NaN & 7;";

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

fn enveloped(body: &str) -> String {
    format!("var out; (() => {{ {OPAQUE} ((H) => {{ {body} }})(globalThis); }})();")
}

const ROWS: [(&str, &str); 7] = [
    (
        "reads.js",
        "out = H.JSON.stringify([1, 2]); H.console.log(out, H.Math.max(3, K));",
    ),
    (
        "computed-reads.js",
        "const j = \"JSON\"; const s = \"stringify\"; H[\"console\"].log(H[j][s]({ a: 1 }));",
    ),
    (
        "inner-shadow.js",
        "const f = (H) => H + 1; H.console.log(f(2), typeof H.Array);",
    ),
    (
        "global-write.js",
        "H.made = 5; H.console.log(H.made, globalThis.made, typeof made);",
    ),
    (
        "value-use.js",
        "const g = H; H.console.log(g === globalThis, Object.keys({ g }).length);",
    ),
    (
        "nested-functions.js",
        "function show(v) { H.console.log(\"v\", v); } [1, 2].forEach((v) => show(v * 2));",
    ),
    (
        "param-reassigned.js",
        "H = { console: { log: (...a) => globalThis.console.log(\"swapped\", ...a) } }; H.console.log(1);",
    ),
];

fn programs() -> Vec<(String, String)> {
    ROWS.iter()
        .map(|(label, body)| (label.to_string(), enveloped(body)))
        .collect()
}

#[test]
fn a_bare_global_wrapper_runs_like_its_source() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, &programs(), &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_global_parameter_becomes_global_this() {
    let out = unsafe_lane(&enveloped(ROWS[0].1));
    assert!(!out.contains("(H) =>"), "{out}");
    assert!(!out.contains("(globalThis)"), "{out}");
}

#[test]
fn a_reassigned_global_parameter_stays() {
    let out = unsafe_lane(&enveloped(ROWS[6].1));
    assert!(out.contains("swapped"), "{out}");
    assert!(out.contains("(globalThis)"), "{out}");
}
