use untwist::{Options, Pipeline};
use untwist_testing::js_files_in;
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const OPAQUE: &str = "var K = +globalThis.NaN & 7; globalThis.console.log(\"key\", K);";

const PRELUDE: &str = "const U = [][0]; const C = {}; const B = {}; \
const each = (o, step) => { for (const v of o) { const s = step(v); if (s !== U && s !== C) { if (s === B) { break; } return s; } } return U; }; \
const keysOf = (o, step) => { for (const v in o) { const s = step(v); if (s !== U && s !== C) { if (s === B) { break; } return s; } } return U; }; \
const loop = (cond, step, runFirst) => { let first = runFirst; while (first || cond()) { first = false; const s = step(); if (s !== U && s !== C) { if (s === B) { break; } return s; } } return U; }; \
const count = (init, test, next, step) => { for (let v = init; test(v); v = next(v)) { const s = step(v); if (s !== U && s !== C) { if (s === B) { break; } return s; } } return U; }; \
const run = (t) => { const g = \"function\"; while (typeof t === g) { t = t(); } return t; };";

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

fn wrapped(body: &str) -> String {
    format!("(() => {{ {OPAQUE} {PRELUDE} {body} }})();")
}

fn node_agrees(programs: &[(String, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, programs, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const RESTORED: [(&str, &str); 6] = [
    (
        "for-with-skip-and-stop.js",
        "let total = 0; count(0, (Q) => Q < 10, (Q) => Q + 1, (Q) => ((G) => G === U ? ((G) => G === U ? (total += Q, U) : G)(Q === 8 ? B : U) : G)(Q === 3 ? C : U)); globalThis.console.log(total);",
    ),
    (
        "while-and-do.js",
        "let n = 5; const seen = []; loop(() => n > 0, () => { seen.push(n); n -= 2; return U; }, false); let r = 0; loop(() => r < 4, () => { r++; return U; }, true); globalThis.console.log(seen.join(\"-\"), r);",
    ),
    (
        "for-in.js",
        "const keys = []; keysOf({ a: 1, b: 2 }, (k) => { keys.push(k); return U; }); globalThis.console.log(keys.join(\"+\"));",
    ),
    (
        "for-of-with-closures.js",
        "const fns = []; each([1, 2, 3], (x) => { fns.push(() => x); return x === 2 ? B : U; }); globalThis.console.log(fns.map((f) => f()).join(\",\"));",
    ),
    (
        "self-application.js",
        "const xs = [\"a\", \"b\", \"c\"]; let i; i = 0; run(((d) => d(d))((r) => i < xs.length ? ((s) => s === B ? U : s !== U && s !== C ? s : (() => { i++; return r(r); }))((globalThis.console.log(xs[i]), U)) : U)); globalThis.console.log(i);",
    ),
    (
        "self-application-skip.js",
        "let i = 0; run(((d) => d(d))((r) => i < 6 ? ((s) => s === B ? U : s !== U && s !== C ? s : (() => { i++; return r(r); }))(i === 1 ? C : i === 4 ? B : (globalThis.console.log(i), U)) : U)); globalThis.console.log(\"end\", i);",
    ),
];

const KEPT: [(&str, &str); 4] = [
    (
        "step-returns-a-value.js",
        "const r = each([1, 2], (x) => x === 2 ? x : U); globalThis.console.log(r);",
    ),
    (
        "step-writes-its-parameter.js",
        "each([1, 2], (x) => { x++; globalThis.console.log(x); return U; });",
    ),
    (
        "first-index-patched.js",
        "Object.defineProperty(Array.prototype, 0, { get() { return NaN; }, configurable: true }); let n = 0; loop(() => n < 2, () => { n++; globalThis.console.log(n); return U; }, false); delete Array.prototype[0];",
    ),
    (
        "step-declares-var.js",
        "each([1], (x) => { var y = x; globalThis.console.log(y); return U; }); globalThis.console.log(typeof y);",
    ),
];

#[test]
fn afterpack_loop_helpers_become_loops() {
    let programs: Vec<(String, String)> = RESTORED
        .iter()
        .map(|(label, body)| (label.to_string(), wrapped(body)))
        .collect();
    for (label, source) in &programs {
        for code in [default_lane(source), unsafe_lane(source)] {
            assert!(!code.contains("step"), "{label}\n{code}");
            assert!(!code.contains("d(d)"), "{label}\n{code}");
        }
    }
    node_agrees(&programs);
}

#[test]
fn unproven_loop_helpers_stay_calls() {
    let programs: Vec<(String, String)> = KEPT
        .iter()
        .map(|(label, body)| (label.to_string(), wrapped(body)))
        .collect();
    for (label, source) in &programs {
        let code = default_lane(source);
        assert!(code.contains("step"), "{label}\n{code}");
    }
    node_agrees(&programs);
}

#[test]
fn afterpack_fixture_loops_restore() {
    let fixtures: Vec<(String, String)> = js_files_in("fixtures/afterpack")
        .into_iter()
        .filter(|(label, _)| label.contains("greeting") || label.contains("control"))
        .filter(|(label, _)| !label.contains("light--"))
        .collect();
    assert_eq!(fixtures.len(), 6);
    for (label, source) in &fixtures {
        let code = unsafe_lane(source);
        let encoded = label.contains("extreme--greeting");
        let restored = !code.contains("step") && !code.contains("(t) =>");
        assert!(restored || encoded, "{label}\n{code}");
    }
    node_agrees(&fixtures);
}

#[test]
fn the_default_lane_proves_the_sentinel_through_afterpack_helpers() {
    let fixtures: Vec<(String, String)> = js_files_in("fixtures/afterpack")
        .into_iter()
        .filter(|(label, _)| label.ends_with("light--control-1.js"))
        .collect();
    assert_eq!(fixtures.len(), 1);
    for (label, source) in &fixtures {
        let code = default_lane(source);
        assert!(!code.contains("runFirst"), "{label}\n{code}");
    }
    node_agrees(&fixtures);
}

#[test]
fn helpers_declared_after_effects_restore_inside_a_later_module_function() {
    let source = wrapped(
        "(() => { const xs = [1, 2, 3]; let t = 0; each(xs, (x) => { t += x; return U; }); globalThis.console.log(\"sum\", t); })(); \
         const later = () => { let n = 0; loop(() => n < 2, () => { n++; return U; }, false); return n; }; globalThis.console.log(later());",
    );
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains("step"), "{code}");
    }
    node_agrees(&[("bundle-envelope-helpers.js".to_string(), source)]);
}

#[test]
fn a_hoisted_function_that_may_run_before_the_helpers_keeps_its_call() {
    let source = format!(
        "(() => {{ {OPAQUE} try {{ f(); }} catch (e) {{ globalThis.console.log(e.name); }} {PRELUDE} \
         function f() {{ each([1], (x) => {{ globalThis.console.log(x); return U; }}); }} f(); }})();"
    );
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("each(["), "{code}");
    }
    node_agrees(&[("hoisted-before-helpers.js".to_string(), source)]);
}

#[test]
fn a_labelled_function_hoists_and_keeps_its_call() {
    let source = format!(
        "(() => {{ {OPAQUE} try {{ f(); }} catch (e) {{ globalThis.console.log(e.name); }} {PRELUDE} \
         a: b: function f() {{ each([1], (x) => {{ globalThis.console.log(x); return U; }}); }} f(); }})();"
    );
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("each(["), "{code}");
    }
    node_agrees(&[("labelled-before-helpers.js".to_string(), source)]);
}

#[test]
fn a_function_expression_that_escapes_and_runs_again_restores_its_loop() {
    let source = wrapped(
        "let later; (function r(n) { later = r; each([n], (x) => { globalThis.console.log(\"ran\", x); return U; }); })(1); later(2);",
    );
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains("each("), "{code}");
    }
    node_agrees(&[("escaping-function.js".to_string(), source)]);
}

const RETURNING: [(&str, &str); 5] = [
    (
        "escapes-and-runs-again.js",
        "let later; const e = (function r(want) { later = r; { const R = each([1, 2], (x) => x === want ? [typeof this + x] : U); if (R !== U) { return R[0]; } } return \"none\"; })(1); globalThis.console.log(e, later(2), later(3));",
    ),
    (
        "while-returns-from-a-branch.js",
        "const find = (xs, want) => { let i = 0; let v; { const R = loop(() => i < xs.length, () => { v = xs[i++]; if (v === want) { globalThis.console.log(\"hit\", i); return [v * 10]; } else { return U; } }, false); if (R !== U) { return R[0]; } } return -1; }; globalThis.console.log(find([1, 2, 3], 2), find([1, 2, 3], 9));",
    ),
    (
        "while-returns-a-boxed-value.js",
        "const first = (xs) => { let i = -1; { const R = loop(() => ++i < xs.length, () => xs[i] > 1 ? (globalThis.console.log(\"at\", i), [xs[i]]) : U, false); if (R !== U) return R[0]; } return null; }; globalThis.console.log(first([0, 1, 5, 7]), first([]));",
    ),
    (
        "trampoline-returns.js",
        "const last = (xs, want) => { let i = xs.length - 1; { const R = run(((d) => d(d))((r) => i >= 0 ? ((s) => s === B ? U : s !== U && s !== C ? s : (() => { --i; return r(r); }))(xs[i] === want ? (globalThis.console.log(\"found\", i), [i]) : U) : U)); if (R !== U) { return R[0]; } } return \"none\"; }; globalThis.console.log(last([4, 5, 4], 4), last([1], 2));",
    ),
    (
        "each-returns.js",
        "const has = (xs) => { { const R = each(xs, (x) => x === \"b\" ? [true] : U); if (R !== U) { return R[0]; } } return false; }; globalThis.console.log(has([\"a\", \"b\"]), has([\"c\"]));",
    ),
];

const RETURNING_KEPT: [(&str, &str); 2] = [
    (
        "result-read-again.js",
        "const f = (xs) => { const R = each(xs, (x) => x > 1 ? [x] : U); if (R !== U) { return R[0]; } return R; }; globalThis.console.log(f([1, 2]), f([0]));",
    ),
    (
        "unboxed-result.js",
        "const f = (xs) => { const R = each(xs, (x) => x > 1 ? x : U); if (R !== U) { return R[0]; } return 0; }; globalThis.console.log(f([1, \"ab\"]), f([0]));",
    ),
];

#[test]
fn loop_helpers_that_return_become_loops_that_return() {
    let programs: Vec<(String, String)> = RETURNING
        .iter()
        .map(|(label, body)| (label.to_string(), wrapped(body)))
        .collect();
    for (label, source) in &programs {
        for code in [default_lane(source), unsafe_lane(source)] {
            assert!(!code.contains("step"), "{label}\n{code}");
            assert!(!code.contains("R[0]"), "{label}\n{code}");
        }
    }
    node_agrees(&programs);
}

#[test]
fn loop_helpers_whose_result_is_not_only_returned_stay_calls() {
    let programs: Vec<(String, String)> = RETURNING_KEPT
        .iter()
        .map(|(label, body)| (label.to_string(), wrapped(body)))
        .collect();
    for (label, source) in &programs {
        for code in [default_lane(source), unsafe_lane(source)] {
            assert!(code.contains("R[0]"), "{label}\n{code}");
        }
    }
    node_agrees(&programs);
}
