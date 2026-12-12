use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const OPAQUE: &str = "var K = +globalThis.NaN & 7; globalThis.console.log(\"key\", K);";

const WRAPPED_PRELUDE: &str = "const U = ([[]] || [788])[0][0]; const C = [{}][0]; const B = ((p) => ({}))(0); \
const each = (o, step) => { for (const v of o) { const s = step([v][0]); if (s !== ([U] || [471])[0] && s !== C) { if (s === B) { break; } return s; } } return U; }; \
const loop = (cond, step, runFirst) => { let first = runFirst; while (first || cond()) { first = false; const s = step(); if (s !== U && s !== C) { if (s === B) { break; } return s; } } return U; }; \
const count = (init, test, next, step) => { for (let v = init; test(v); v = next(v)) { const s = step(v); if (s !== U && s !== C) { if (s === B) { break; } return s; } } return U; };";

const CHOSEN_PRELUDE: &str = "const U = [][0]; const C = {}; const B = {}; \
const each = (o, step) => { for (const v of o) { const s = (true ? step : 614)(v); if (s !== U && s !== C) { if (s === B) { break; } return s; } } return U; }; \
const loop = (cond, step, runFirst) => { let first = runFirst; while (first || (false ? 77 : cond)()) { first = false; const s = (false ? 782 : step)(); if (s !== U && s !== C) { if (s === B) { break; } return s; } } return U; }; \
const count = (init, test, next, step) => { for (let v = init; (true ? test : 0)(v); v = (true ? next : 959)(v)) { const s = (true ? step : 969)(v); if (s !== U && s !== C) { if (s === B) { break; } return s; } } return U; };";

const HELD_PRELUDE: &str = "const U = [][0]; const C = {}; const B = {}; \
const each = (o, step) => { for (const v of ((P, Q, R) => { return P = o; })()) { const s = step(v); if (s !== U && s !== C) { if (s === B) { break; } return s; } } return U; };";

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

fn wrapped(prelude: &str, body: &str) -> String {
    format!("(() => {{ {OPAQUE} {prelude} {body} }})();")
}

fn node_agrees(programs: &[(String, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, programs, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const NAMES: [(&str, &str); 1] = [(
    "boxed-function-keeps-no-name.js",
    "const named = [function () {}][0]; const picked = true ? () => 1 : 0; const made = ((p) => class {})(0); globalThis.console.log(JSON.stringify([named.name, picked.name, made.name]));",
)];

fn rows(prelude: &str, table: &[(&str, &str)]) -> Vec<(String, String)> {
    table
        .iter()
        .map(|(label, body)| (label.to_string(), wrapped(prelude, body)))
        .collect()
}

const RESTORED: [(&str, &str); 3] = [
    (
        "wrapped-markers-for.js",
        "let total = 0; count(0, (Q) => Q < 10, (Q) => Q + 1, (Q) => ((G) => G === U ? ((G) => G === U ? (total += Q, U) : G)(Q === 8 ? B : U) : G)(Q === 3 ? C : U)); globalThis.console.log(total);",
    ),
    (
        "wrapped-markers-while.js",
        "let n = 5; const seen = []; loop(() => n > 0, () => { seen.push(n); n -= 2; return U; }, false); globalThis.console.log(seen.join(\"-\"));",
    ),
    (
        "wrapped-markers-each.js",
        "const got = []; each([1, 2, 3], (x) => { got.push(x); return x === 2 ? B : U; }); globalThis.console.log(got.join(\",\"));",
    ),
];

const UNWRAPPED_LIKE_NODE: [(&str, &str); 7] = [
    (
        "boxed-callee-keeps-this.js",
        "const o = { m() { return Array.isArray(this); } }; globalThis.console.log([o.m][0](), (true ? o.m : 0)(), ((p) => o.m)(0)());",
    ),
    (
        "boxed-typeof-keeps-the-throw.js",
        "try { globalThis.console.log(typeof [missingName][0]); } catch (e) { globalThis.console.log(e.name); }",
    ),
    (
        "boxed-iterable-error-text.js",
        "try { for (const v of [5][0]) {} } catch (e) { globalThis.console.log(e.message); } try { [...(true ? 5 : 0)]; } catch (e) { globalThis.console.log(e.message); }",
    ),
    (
        "boxed-callee-error-text.js",
        "const f = 5; try { (true ? f : 0)(); } catch (e) { globalThis.console.log(e.message); } try { ((p) => f)(0)(); } catch (e) { globalThis.console.log(e.message); }",
    ),
    (
        "boxed-fresh-object-each-time.js",
        "const made = []; for (let i = 0; i < 2; i++) { made.push([{}][0], ((p) => ({}))(0)); } globalThis.console.log(made[0] === made[2], made[1] === made[3], made[0] === made[1]);",
    ),
    (
        "boxed-delete-and-parameter.js",
        "const o = { a: 1 }; globalThis.console.log(delete [o.a][0], o.a, ((p) => p + 1)(1), ((p) => ({ p }))(2).p);",
    ),
    (
        "boxed-effects-run-once.js",
        "let n = 0; const bump = () => ++n; const a = [bump()][0]; const b = ([bump()] || [bump()])[0]; globalThis.console.log(a, b, n);",
    ),
];

const HELD: [(&str, &str); 2] = [
    (
        "wrapped-iterable-literal.js",
        "const got = []; each([1, 2, 3], (x) => { got.push(x); return U; }); globalThis.console.log(got.join(\",\"));",
    ),
    (
        "wrapped-iterable-error-text.js",
        "let xs = 5; try { each(xs, (x) => U); } catch (e) { globalThis.console.log(e.message); } xs = [\"a\"]; each(xs, (x) => { globalThis.console.log(x); return U; });",
    ),
];

#[test]
fn wrapped_markers_and_sentinels_restore_the_loops() {
    let programs = rows(WRAPPED_PRELUDE, &RESTORED);
    for (label, source) in &programs {
        for code in [default_lane(source), unsafe_lane(source)] {
            assert!(!code.contains("step"), "{label}\n{code}");
            assert!(!code.contains("[0]"), "{label}\n{code}");
        }
    }
    node_agrees(&programs);
}

const PINNED: [(&str, &str); 2] = [
    (
        "pinned-while.js",
        "let n = 3; const got = []; (0, loop)(() => n > 0, () => { got.push(n); n -= 1; return U; }, false); globalThis.console.log(got.join(\",\"));",
    ),
    (
        "pinned-for.js",
        "let total = 0; (0, count)(0, (Q) => Q < 5, (Q) => Q + 1, (Q) => { total += Q; return U; }); globalThis.console.log(total);",
    ),
];

#[test]
fn helpers_that_call_through_a_literal_choice_restore() {
    let mut programs = rows(CHOSEN_PRELUDE, &RESTORED);
    programs.extend(rows(CHOSEN_PRELUDE, &PINNED));
    for (label, source) in &programs {
        for code in [default_lane(source), unsafe_lane(source)] {
            assert!(!code.contains("step"), "{label}\n{code}");
        }
    }
    node_agrees(&programs);
}

#[test]
fn literal_wrappers_unwrap_only_where_nothing_observes_them() {
    let programs = rows(WRAPPED_PRELUDE, &UNWRAPPED_LIKE_NODE);
    node_agrees(&programs);
    let fresh = &programs[4].1;
    for code in [default_lane(fresh), unsafe_lane(fresh)] {
        assert!(!code.contains("[{}]"), "{code}");
        assert!(!code.contains("=> ({})"), "{code}");
    }
}

#[test]
fn the_default_lane_keeps_unnamed_functions_unnamed() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs = rows(WRAPPED_PRELUDE, &NAMES);
    let runs: [Mode<'_>; 1] = [("default", &default_lane)];
    let wrong = node_rows::mismatches(&node, &programs, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_wrapped_iterable_restores_with_its_error_text() {
    let programs = rows(HELD_PRELUDE, &HELD);
    for (label, source) in &programs {
        for code in [default_lane(source), unsafe_lane(source)] {
            assert!(!code.contains("step"), "{label}\n{code}");
        }
    }
    node_agrees(&programs);
}
