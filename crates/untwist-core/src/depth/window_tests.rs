use super::{scan_pass_in_windows, Goal, Limits, CODE_WINDOW, UNLIMITED};

const SNIPPETS: [&str; 12] = [
    "",
    ";",
    "a = b ? c : d;\nlet x = (y) => { return [1, 2, {z: 3}]; }",
    "var s = `a${b + `c${d}`}e`; f(/re[/]g/.test(s));",
    "async function f() { await g(); for await (const x of y) {} }",
    "x = a\n-1\n++b\nif (c) d; else e",
    "const el = <div a={b}>{c}<span/></div>;",
    "label: for (;;) { break label; } switch (a) { case 1: default: }",
    "class A extends B { static #p = 1; get q() { return this.#p; } }",
    "import {a as b} from 'c'; export default function () {}",
    "let [a, {b}] = c; using d = e;",
    "((((((((((a))))))))))",
];

const TIGHT: Limits = Limits {
    nesting: 6,
    ..UNLIMITED
};

fn window_sizes() -> [usize; 7] {
    [0, 1, 2, 3, CODE_WINDOW - 1, CODE_WINDOW, usize::MAX]
}

fn outcome(source: &str, limits: &Limits, goal: Goal, window: usize) -> String {
    match scan_pass_in_windows(source, (limits, goal, false), window) {
        Ok(pass) => format!("{:?} {} {}", pass.result, pass.divergent, pass.doubted),
        Err(refusal) => format!("{refusal:?}"),
    }
}

fn assert_window_free(source: &str) {
    for limits in [&UNLIMITED, &TIGHT] {
        for goal in [Goal::Module, Goal::Script] {
            let whole = outcome(source, limits, goal, usize::MAX);
            for window in window_sizes() {
                assert_eq!(
                    outcome(source, limits, goal, window),
                    whole,
                    "window {window}"
                );
            }
        }
    }
}

fn boundary_counts() -> [usize; 6] {
    [
        0,
        1,
        CODE_WINDOW - 2,
        CODE_WINDOW - 1,
        CODE_WINDOW,
        CODE_WINDOW + 1,
    ]
}

#[test]
fn every_snippet_scans_the_same_in_any_window_size() {
    for snippet in SNIPPETS {
        assert_window_free(snippet);
    }
}

#[test]
fn a_run_of_tokens_around_the_window_size_scans_the_same() {
    for count in boundary_counts() {
        assert_window_free(&";".repeat(count));
    }
}

#[test]
fn a_mode_change_or_refusal_at_the_window_boundary_scans_the_same() {
    for count in boundary_counts() {
        let lead = ";".repeat(count);
        for tail in ["`a${b}c`;d", "(((((((a)))))))", "x = <a>{b}</a>", "await x"] {
            assert_window_free(&format!("{lead}{tail}"));
        }
    }
}
