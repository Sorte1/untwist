use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const OPQ: &str = "var K = +globalThis.NaN & 7; globalThis.console.log(\"key\", K);";
const AP: &str = "const U = [][0]; const C = {}; const B = {}; \
const each = (o, step) => { for (const v of o) { const s = step(v); if (s !== U && s !== C) { if (s === B) { break; } return s; } } return U; }; \
const count = (init, test, next, step) => { for (let v = init; test(v); v = next(v)) { const s = step(v); if (s !== U && s !== C) { if (s === B) { break; } return s; } } return U; }; \
const run = (t) => { const g = \"function\"; while (typeof t === g) { t = t(); } return t; };";
const INPUT_BREAK: &str = "\n//@@ next input\n";

fn wrapped(body: &str) -> String {
    format!("(() => {{ {OPQ} {AP} {body} }})();")
}

fn lane(sources: &[&str], unsafe_transforms: bool) -> String {
    let options = Options {
        unsafe_transforms,
        unpack: false,
        ..Options::default()
    };
    Pipeline::new(options).run_many(sources).codes.join("\n")
}

fn default_lane(source: &str) -> String {
    lane(&source.split(INPUT_BREAK).collect::<Vec<_>>(), false)
}

fn unsafe_lane(source: &str) -> String {
    lane(&source.split(INPUT_BREAK).collect::<Vec<_>>(), true)
}

fn node_equal(label: &str, source: &str) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let default_run = |_: &str| default_lane(source);
    let unsafe_run = |_: &str| unsafe_lane(source);
    let modes: [Mode<'_>; 2] = [("default", &default_run), ("unsafe", &unsafe_run)];
    let rows = [(label.to_string(), source.replace(INPUT_BREAK, "\n"))];
    let wrong = node_rows::mismatches(&node, &rows, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_site_that_runs_while_its_helper_is_in_the_tdz_keeps_the_call() {
    let source = format!(
        "(() => {{ {OPQ} try {{ f(); }} catch (e) {{ console.log(e.name); }} {AP} \
         function f() {{ each([1, 2], (x) => {{ console.log(x); return U; }}); }} }})();"
    );
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("each("), "{code}");
    }
    node_equal("tdz.js", &source);
}

#[test]
fn a_step_naming_yield_or_await_keeps_the_call() {
    let generator = format!(
        "var yield = 7; {}",
        wrapped(
            "function* g() { each([1, 2], (x) => { console.log(x, yield); return U; }); } \
             for (const q of g()) console.log('yielded', q);"
        )
    );
    let asynchronous = format!(
        "var await = (x) => x + 1; {}",
        wrapped(
            "async function g() { each([1, 2], (x) => { console.log(await (x)); return U; }); console.log('sync end'); } \
             g(); console.log('after call');"
        )
    );
    for source in [&generator, &asynchronous] {
        for code in [default_lane(source), unsafe_lane(source)] {
            assert!(code.contains("each("), "{code}");
        }
    }
    node_equal("yield.js", &generator);
    node_equal("await.js", &asynchronous);
}

#[test]
fn a_closure_made_in_the_next_arrow_keeps_the_counted_call() {
    let source = wrapped(
        "const fs = []; const keep = (f, r) => { fs.push(f); return r; }; \
         count(0, (v) => v < 2, (v) => keep(() => v, v + 1), (v) => { console.log('i', v); return U; }); \
         console.log(fs.map((f) => f()).join(','));",
    );
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("count("), "{code}");
    }
    node_equal("next-closure.js", &source);
}

#[test]
fn a_trampoline_whose_string_differs_only_in_spaces_is_not_a_trampoline() {
    let source = wrapped(
        "const run2 = (t) => { const g = 'func tion'; while (typeof t === g) { t = t(); } return t; }; \
         let i = 0; \
         run2(((d) => d(d))((r) => i < 3 ? ((s) => s === B ? U : s !== U && s !== C ? s : (() => { i++; return r(r); }))((console.log(i), U)) : U)); \
         console.log('end', i);",
    );
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("run2("), "{code}");
    }
    node_equal("tramp-space.js", &source);
}

#[test]
fn a_step_with_a_label_keeps_the_call() {
    let source =
        wrapped("L: { each([1], (x) => { L: for (;;) { break L; } console.log(x); return U; }); }");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("each("), "{code}");
    }
    node_equal("label.js", &source);
}

#[test]
fn iterating_a_value_that_is_not_iterable_keeps_the_helper_message() {
    let source = wrapped(
        "function g(q) { try { each(q, (x) => U); } catch (e) { console.log(e.message); } } g(5); g(null); \
         try { each(undefined, (x) => U); } catch (e) { console.log(e.message); }",
    );
    node_equal("iterated-message.js", &source);
}

#[test]
fn helpers_another_input_names_are_kept() {
    let first =
        format!("{AP} (() => {{ {OPQ} each([1], (x) => {{ console.log(x); return U; }}); }})();");
    let source = format!("{first}{INPUT_BREAK}console.log(typeof C, typeof each, typeof U);");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("const each"), "{code}");
    }
    node_equal("shared-helpers.js", &source);
}

#[test]
fn a_state_that_is_a_parameter_read_through_arguments_is_kept() {
    let source = format!(
        "(() => {{ {OPQ} }})(); function f(s) {{ var s = 1; \
         while (s !== 3) s = s === 1 ? (console.log(arguments[0]), 2) : (console.log(arguments[0]), 3); \
         console.log('after', arguments[0]); }} f(0);"
    );
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("while"), "{code}");
    }
    node_equal("state-arguments.js", &source);
}
