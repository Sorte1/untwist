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

const BRANCHED: [(&str, &str); 4] = [
    (
        "escapes-and-runs-again.js",
        "let later; globalThis.console.log((function r(a) { later = r; let out; let s = 0; while ((s ^ 0) !== 9) { s = (s ^ 0) === 0 ? a ? 1 : 2 : (s ^ 0) === 1 ? (out = \"yes\", 9) : (s ^ 0) === 2 ? a === null ? 3 : 4 : (s ^ 0) === 3 ? (() => { throw new Error(\"null\"); })() : (out = \"no\", 9); } return out; })(0)); globalThis.console.log(later(1), later(0)); try { later(null); } catch (e) { globalThis.console.log(e.message); }",
    ),
    (
        "forks-and-throws.js",
        "function f(t, j) { let r; let g = 6; while ((g ^ 0) !== 8) { g = (g ^ 0) === 7 ? (globalThis.console.log(\"seven\"), 1) : (g ^ 0) === 0 ? j === \"throw\" ? 5 : 4 : (g ^ 0) === 3 ? t === 2 ? 0 : 7 : (g ^ 0) === 4 ? (r = [j], 8) : (g ^ 0) === 2 ? (() => { throw new Error(\"running\"); })() : (g ^ 0) === 5 ? (() => { throw j; })() : (g ^ 0) === 6 ? t === 1 ? 2 : 3 : (globalThis.console.log(\"one\"), 8); } return r ? r[0] : \"end\"; } for (const [t, j] of [[1, \"a\"], [2, \"throw\"], [2, \"x\"], [3, \"y\"]]) { try { globalThis.console.log(f(t, j)); } catch (e) { globalThis.console.log(\"caught\", String(e)); } }",
    ),
    (
        "merge-after-fork.js",
        "function f(a) { let s = 2; while ((s ^ 0) !== 6) { s = (s ^ 0) === 2 ? a > 1 ? 3 : 4 : (s ^ 0) === 3 ? (globalThis.console.log(\"big\"), 1) : (s ^ 0) === 4 ? (globalThis.console.log(\"small\"), a < 0 ? 5 : 1) : (s ^ 0) === 5 ? (globalThis.console.log(\"negative\"), 1) : (globalThis.console.log(\"joined\", a), 6); } } f(2); f(0); f(-1);",
    ),
    (
        "early-exit.js",
        "function f(a) { let out; let s = 0; while ((s ^ 0) !== 9) { s = (s ^ 0) === 0 ? a ? 1 : 3 : (s ^ 0) === 1 ? (globalThis.console.log(\"in\"), a > 1 ? 2 : 3) : (s ^ 0) === 2 ? (out = \"early\", 9) : (out = \"late\", 9); } return out; } globalThis.console.log(f(0), f(1), f(2));",
    ),
];

const KEPT: [(&str, &str); 7] = [
    (
        "needs-duplication.js",
        "(() => { const f = (a, b) => { let s = 0; while ((s ^ 0) !== 4) { s = (s ^ 0) === 0 ? a ? 1 : 2 : (s ^ 0) === 1 ? b ? 3 : 2 : (s ^ 0) === 2 ? (globalThis.console.log(\"two\"), 3) : (globalThis.console.log(\"three\"), 4); } }; f(1, 1); f(1, 0); f(0, 0); })();",
    ),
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
fn branching_state_machines_become_ifs() {
    for (label, source) in rows(&BRANCHED) {
        for code in [default_lane(&source), unsafe_lane(&source)] {
            assert!(!code.contains("while"), "{label}\n{code}");
        }
    }
    node_agrees(&rows(&BRANCHED));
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
