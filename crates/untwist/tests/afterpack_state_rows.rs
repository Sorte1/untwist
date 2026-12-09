use untwist::{Options, Pipeline};
use untwist_testing::js_files_in;
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const STATE_TEST: &str = "^ 0) !==";

const PRELUDE: &str =
    "(() => { var K = +globalThis.NaN & 7; globalThis.console.log(\"key\", K); })();";

fn with_prelude(source: &str) -> String {
    format!("{PRELUDE}{source}")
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

fn default_lane(source: &str) -> String {
    lane(source, false)
}

fn unsafe_lane(source: &str) -> String {
    lane(source, true)
}

fn rows(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter()
        .map(|(label, source)| (label.to_string(), with_prelude(source)))
        .collect()
}

fn node_agrees(programs: &[(String, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, programs, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const UNROLLED: [(&str, &str); 3] = [
    (
        "reverse-order.js",
        "(() => { let a; let s = 2; while ((s ^ 0) !== 3) { s = (s ^ 0) === 1 ? (a = 2, globalThis.console.log(\"b\", a), 3) : (s ^ 0) === 0 ? (globalThis.console.log(\"c\"), 1) : (globalThis.console.log(\"a\"), 0); } globalThis.console.log(a); })();",
    ),
    (
        "masked-keys.js",
        "function f(x) { let s = 5; while ((s ^ 6) !== 0) s = (s ^ 6) === 3 ? (globalThis.console.log(x + 1), 7) : (s ^ 6) === 2 ? (x = x * 2, globalThis.console.log(\"twice\", x), 6) : (x = x - 1, 4); return x; } globalThis.console.log(f(10));",
    ),
    (
        "throws-midway.js",
        "(() => { try { let s = 0; while ((s ^ 0) !== 2) { s = (s ^ 0) === 1 ? (globalThis.console.log(\"never\"), 2) : (globalThis.console.log(\"one\"), null.x, 1); } } catch (e) { globalThis.console.log(e.constructor.name); } })();",
    ),
];

const KEPT: [(&str, &str); 6] = [
    (
        "cycle.js",
        "(() => { let s = 0, n = 0; while ((s ^ 0) !== 2) { s = (s ^ 0) === 0 ? (n++, n > 3 ? 2 : 1) : (s ^ 0) === 1 ? (globalThis.console.log(n), 0) : 2; } })();",
    ),
    (
        "revisits.js",
        "(() => { let n = 0; let s = 0; while ((s ^ 0) !== 2) { s = (s ^ 0) === 0 ? (n++, 1) : (globalThis.console.log(n), 0); if (n > 3) break; } })();",
    ),
    (
        "state-read-in-effect.js",
        "(() => { let s = 0; while ((s ^ 0) !== 2) { s = (s ^ 0) === 0 ? (globalThis.console.log(s), 1) : (globalThis.console.log(\"x\"), 2); } })();",
    ),
    (
        "const-state.js",
        "(() => { try { const s = 0; while ((s ^ 0) !== 1) { s = (s ^ 0) === 0 ? (globalThis.console.log(\"x\"), 1) : 1; } } catch (e) { globalThis.console.log(e.constructor.name); } })();",
    ),
    (
        "top-level-state.js",
        "let s = 0; while ((s ^ 0) !== 1) { s = (s ^ 0) === 0 ? (globalThis.console.log(\"x\"), 1) : 1; } globalThis.console.log(s);",
    ),
    (
        "state-read-after.js",
        "(() => { let s = 0; while ((s ^ 0) !== 1) { s = (s ^ 0) === 0 ? (globalThis.console.log(\"x\"), 1) : 1; } globalThis.console.log(s); })();",
    ),
];

#[test]
fn proven_state_machines_become_their_sequence() {
    for (label, source) in rows(&UNROLLED) {
        for code in [default_lane(&source), unsafe_lane(&source)] {
            assert!(!code.contains("while"), "{label}\n{code}");
        }
    }
    node_agrees(&rows(&UNROLLED));
}

#[test]
fn unproven_state_machines_stay_loops() {
    for (label, source) in rows(&KEPT) {
        for code in [default_lane(&source), unsafe_lane(&source)] {
            assert!(code.contains("while"), "{label}\n{code}");
        }
    }
    node_agrees(&rows(&KEPT));
}

#[test]
fn afterpack_state_machines_unflatten_in_both_lanes() {
    let fixtures: Vec<(String, String)> = js_files_in("fixtures/afterpack")
        .into_iter()
        .filter(|(label, _)| !label.contains("light--"))
        .collect();
    assert_eq!(fixtures.len(), 24);
    for (label, source) in &fixtures {
        for code in [default_lane(source), unsafe_lane(source)] {
            assert!(!code.contains(STATE_TEST), "{label}\n{code}");
        }
    }
    node_agrees(&fixtures);
}
