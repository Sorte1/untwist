use untwist::{Options, Pipeline};
use untwist_testing::js_files_in;
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const INIT: &str = "var a, b; var done; function init() { if (done) return; done = !0; a = 2; b = () => a + 1; } init(); \
import { format } from \"node:util\"; \
export function show(x) { init(); return format(\"%d\", b() + x); } \
console.log(show(3), typeof this);";

const BLOCK_INIT: &str = "var a, b; var done; function init() { if (!done) { done = 1; a = 2; b = () => a + 1; } } init(); \
export function show(x) { init(); return b() + x; } \
console.log(show(4));";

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

fn node_agrees(programs: &[(String, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, programs, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn rows(programs: &[(&str, &str)]) -> Vec<(String, String)> {
    programs
        .iter()
        .map(|(label, source)| (label.to_string(), source.to_string()))
        .collect()
}

fn module_fixture(name: &str) -> String {
    js_files_in("fixtures/afterpack-options")
        .into_iter()
        .find(|(label, _)| label.ends_with(&format!("/{name}")))
        .map(|(_, source)| source)
        .unwrap_or_else(|| panic!("no fixture {name}"))
}

#[test]
fn a_run_once_init_function_is_inlined_where_the_module_calls_it() {
    let this_read = INIT.replace("a = 2;", "a = typeof this === \"undefined\" ? 2 : 3;");
    for source in [INIT, BLOCK_INIT, &this_read] {
        for code in [default_lane(source), unsafe_lane(source)] {
            assert!(!code.contains("done"), "{code}");
            assert!(!code.contains("init"), "{code}");
        }
    }
    node_agrees(&rows(&[
        ("init.js", INIT),
        ("block-init.js", BLOCK_INIT),
        ("this-read.js", &this_read),
    ]));
}

#[test]
fn an_init_function_stays_when_an_import_may_call_back_before_the_module_runs() {
    let source = INIT.replace("node:util", "./util.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("done"), "{code}");
    }
}

#[test]
fn an_init_function_stays_when_something_else_calls_it_or_reads_its_flag() {
    let called_late = INIT.replace(
        "console.log(show(3)",
        "(() => init())(); console.log(show(3)",
    );
    let flag_read = INIT.replace(
        "console.log(show(3)",
        "console.log(done); console.log(show(3)",
    );
    let arguments_read = INIT.replace("a = 2;", "a = arguments.length + 2;");
    let runs_first = INIT.replace("init(); import", "console.log(1); init(); import");
    for source in [&called_late, &flag_read, &arguments_read, &runs_first] {
        for code in [default_lane(source), unsafe_lane(source)] {
            assert!(code.contains("done"), "{source}\n{code}");
        }
    }
    node_agrees(&rows(&[
        ("called-late.js", &called_late),
        ("flag-read.js", &flag_read),
        ("arguments-read.js", &arguments_read),
        ("runs-first.js", &runs_first),
    ]));
}

#[test]
fn light_module_output_decodes_its_strings_under_unsafe() {
    let source = module_fixture("light--module-1.js");
    let code = unsafe_lane(&source);
    assert!(!code.contains("% 95"), "{code}");
    assert!(code.contains("\"bolt\""), "{code}");
    node_agrees(&[("light--module-1.js".to_string(), source)]);
}

const LATE_KEY: &str =
    "var early = [][k ^ 7]; var sum = k + 1; var read = () => k; var copy = () => read(); \
var k = +(k === k ? globalThis : 0).NaN | 7; k = k * 3 + 1; \
export const x = 1; console.log(early, sum, read(), copy());";

#[test]
fn a_module_key_set_after_its_first_reads_folds_each_read_to_what_it_sees() {
    let aliased = LATE_KEY
        .replace("var k =", "var g = globalThis; var k =")
        .replace("? globalThis :", "? g :");
    for code in [
        default_lane(LATE_KEY),
        unsafe_lane(LATE_KEY),
        unsafe_lane(&aliased),
    ] {
        assert!(!code.contains(".NaN"), "{code}");
        assert!(code.contains("[][7]") && code.contains("22, 22"), "{code}");
    }
    node_agrees(&rows(&[
        ("late-key.js", LATE_KEY),
        ("aliased-key.js", &aliased),
    ]));
}

#[test]
fn a_module_key_stays_when_a_closure_that_reads_it_runs_before_it_is_set() {
    let called_early = LATE_KEY.replace("var k =", "var seen = read(); var k =");
    let leaked = LATE_KEY
        .replace("console.log(early", "console.log(seen(), early")
        .replace(
            "var copy = () => read();",
            "var copy = () => read(); var seen = copy; seen();",
        );
    for source in [&called_early, &leaked] {
        for code in [default_lane(source), unsafe_lane(source)] {
            assert!(code.contains(".NaN"), "{source}\n{code}");
        }
    }
    node_agrees(&rows(&[
        ("called-early.js", &called_early),
        ("leaked.js", &leaked),
    ]));
}

#[test]
fn a_module_key_stays_when_the_function_that_reads_it_early_can_run_again() {
    let key = "var k = +(k === k ? globalThis : 0).NaN | 7; k = k * 3 + 1;";
    let sources = [
        ("own-name.js", "var later; var e = (function r(n) { later = r; return k ^ 7; })(0); KEY export const x = 1; console.log(e, later(1));"),
        ("own-name-property.js", "var o = {}; var e = [(function r(n) { o.f = r; return k ^ 7; })(0), k]; KEY export const x = 1; console.log(e, [o.f(1), k]);"),
        ("own-name-nested.js", "var later; var e = (function r(n) { later = () => r(0); return ((z) => k ^ 7)(1); })(0); KEY export const x = 1; console.log(e, later(1));"),
    ];
    let programs = rows(&sources)
        .into_iter()
        .map(|(label, source)| (label, source.replace("KEY", key)))
        .collect::<Vec<_>>();
    for (label, source) in &programs {
        for code in [default_lane(source), unsafe_lane(source)] {
            assert!(code.contains("NaN"), "{label}\n{code}");
        }
    }
    node_agrees(&programs);
}

#[test]
fn a_module_key_stays_when_the_function_that_reads_it_early_names_its_arguments() {
    let source = "var c; try { (function (n) { c = arguments.callee; return k ^ 7; })(0); } \
catch (e) { console.log(e.constructor.name); } \
var k = +(k === k ? globalThis : 0).NaN | 7; k = k * 3 + 1; export const x = 1; console.log(k);";
    for code in [default_lane(source), unsafe_lane(source)] {
        assert!(code.contains("NaN"), "{code}");
    }
    node_agrees(&rows(&[("own-arguments.js", source)]));
}

#[test]
fn an_early_module_key_read_under_delete_stays_valid_strict_code() {
    let source = "console.log(delete (k * 1), typeof (k * 1), delete ((k + 0))); \
var k = +(k === k ? globalThis : 0).NaN | 7; k = k * 3 + 1; export const x = 1; console.log(k);";
    node_agrees(&rows(&[("early-delete.js", source)]));
}

#[test]
fn a_module_key_folds_when_the_function_that_reads_it_early_runs_once() {
    let source = "var e = [(function (n) { return k ^ 7; })(0), ((n) => k ^ 7)(0)]; \
var k = +(k === k ? globalThis : 0).NaN | 7; k = k * 3 + 1; export const x = 1; console.log(e, k);";
    for code in [default_lane(source), unsafe_lane(source)] {
        assert!(!code.contains("NaN"), "{code}");
    }
    node_agrees(&rows(&[("runs-once.js", source)]));
}

#[test]
fn keyed_module_output_decodes_after_its_late_key_folds_under_unsafe() {
    let names = [
        "medium--module-1.js",
        "medium--module-2.js",
        "medium--module-3.js",
        "hard--module-1.js",
    ];
    let programs: Vec<(String, String)> = names
        .iter()
        .map(|name| (name.to_string(), module_fixture(name)))
        .collect();
    for (name, source) in &programs {
        let code = unsafe_lane(source);
        assert!(!code.contains("% 95"), "{name}\n{code}");
        assert!(code.contains("\"bolt\""), "{name}\n{code}");
    }
    node_agrees(&programs);
}
