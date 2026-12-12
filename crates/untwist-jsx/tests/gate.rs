use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use untwist_core::pass::{PassOptions, RunReport};
use untwist_core::print::{print, PrintStyle};
use untwist_core::semantic::build_scoping;
use untwist_jsx::{
    audit_jsx_for_tests, gate_off_for_tests, plannable, run_jsx, wrong_gate_for_tests,
};

fn opts(extended: bool) -> PassOptions {
    PassOptions {
        unsafe_transforms: true,
        extended,
        ..PassOptions::default()
    }
}

fn gate(source: &str, extended: bool) -> bool {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    let sem = build_scoping(&parsed.program);
    plannable(&parsed.program, &sem.scoping, extended)
}

fn run(source: &str, extended: bool) -> (String, RunReport) {
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, source);
    let sem = build_scoping(&parsed.program);
    let (_sem, report) = run_jsx(&alloc, &mut parsed.program, sem, &opts(extended));
    (print(&parsed.program, PrintStyle::Pretty), report)
}

const PLANNABLE: [&str; 7] = [
    "React.createElement(\"div\", null);",
    "jsx(\"div\", {});",
    "f((0, r.jsxs)(\"a\", {}));",
    "var r = require(\"react\");\nr.createElement(\"div\", null);",
    "import R from \"react\";\nR.createElement(\"div\", null);",
    "var q = window.React;\nfunction f() { return q.createElement(\"div\", 1); }",
    "React.createElement(\"div\", { get a() {} });",
];

const IDLE: [&str; 5] = [
    "document.createElement(\"div\");",
    "var d = document;\nd.createElement(\"div\", null);",
    "foo.bar(1, 2);\nReact.render(x);",
    "var r = require(\"preact\");\nr.createElement(\"div\", null);",
    "var x = 1;",
];

#[test]
fn the_gate_admits_every_call_a_jsx_plan_can_start_from() {
    for source in PLANNABLE {
        assert!(gate(source, true), "{source}");
    }
    assert!(gate("React.createElement(\"div\", null);", false));
    assert!(gate("jsxDEV(\"div\", {});", false));
}

#[test]
fn the_gate_skips_programs_with_no_pragma_call() {
    for source in IDLE {
        assert!(!gate(source, true), "{source}");
    }
    assert!(!gate(
        "var r = require(\"react\");\nr.createElement(\"div\", null);",
        false
    ));
}

fn same_report(gated: &RunReport, ungated: &RunReport) {
    assert_eq!(gated.iterations, ungated.iterations);
    assert_eq!(gated.total_changes, ungated.total_changes);
    assert_eq!(gated.prepare_changes, ungated.prepare_changes);
    assert_eq!(gated.per_pass, ungated.per_pass);
    assert_eq!(gated.fixpoint_per_pass, ungated.fixpoint_per_pass);
    assert_eq!(
        gated.iteration_elapsed.len(),
        ungated.iteration_elapsed.len()
    );
    assert_eq!(gated.stop, ungated.stop);
    assert_eq!(gated.notes, ungated.notes);
    assert_eq!(gated.heap_charged, ungated.heap_charged);
}

#[test]
fn a_gated_run_reports_what_the_traversal_reports() {
    for source in IDLE {
        for extended in [false, true] {
            let (gated_code, gated) = run(source, extended);
            gate_off_for_tests(true);
            let (code, ungated) = run(source, extended);
            gate_off_for_tests(false);
            assert_eq!(gated_code, code, "{source}");
            same_report(&gated, &ungated);
        }
    }
}

#[test]
#[should_panic(expected = "jsx audit")]
fn the_jsx_audit_catches_a_wrong_gate() {
    audit_jsx_for_tests(true);
    wrong_gate_for_tests(true);
    run("React.createElement(\"div\", null);", true);
}
