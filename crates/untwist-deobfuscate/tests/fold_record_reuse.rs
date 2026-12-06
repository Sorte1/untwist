mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};

use common::pass_options;
use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use untwist_core::pass::skip::audit_skips_for_tests;
use untwist_core::pass::{run_once, PassGroup, PassOptions};
use untwist_core::print::{print, PrintStyle};
use untwist_core::semantic::build_scoping;
use untwist_deobfuscate::fold_chains::counted::fresh_records_for_tests;
use untwist_deobfuscate::fold_chains::{boxed, forget_code_text_record};

const CODE_TEXT: &str =
    "Function(source)();\nconsole.log(\"cba\".split(\"\").reverse().join(\"\"));\n";
const PLAIN: &str = "console.log(\"cba\".split(\"\").reverse().join(\"\"));\n";

fn options() -> PassOptions {
    PassOptions {
        extended: true,
        ..pass_options()
    }
}

fn fresh_records_over_two_runs(source: &str) -> (usize, String) {
    forget_code_text_record();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, source);
    let before = fresh_records_for_tests();
    for _ in 0..2 {
        let sem = build_scoping(&parsed.program);
        let mut group = PassGroup::from_ctors(&[boxed], options());
        run_once(&alloc, &mut parsed.program, sem, &mut group);
    }
    let code = print(&parsed.program, PrintStyle::Pretty);
    (fresh_records_for_tests() - before, code)
}

#[test]
fn a_code_text_record_is_reused_for_the_same_program() {
    let (fresh, code) = fresh_records_over_two_runs(CODE_TEXT);
    assert_eq!(fresh, 1, "{code}");
    assert!(code.contains("reverse()"), "{code}");
}

#[test]
fn a_record_without_code_text_is_computed_again() {
    let (fresh, code) = fresh_records_over_two_runs(PLAIN);
    assert_eq!(fresh, 2, "{code}");
    assert!(code.contains("console.log(\"abc\")"), "{code}");
}

#[test]
fn the_skip_audit_catches_a_reused_record_whose_code_text_site_is_gone() {
    forget_code_text_record();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, CODE_TEXT);
    let sem = build_scoping(&parsed.program);
    let mut group = PassGroup::from_ctors(&[boxed], options());
    run_once(&alloc, &mut parsed.program, sem, &mut group);
    parsed.program.body.remove(0);
    let sem = build_scoping(&parsed.program);
    let mut group = PassGroup::from_ctors(&[boxed], options());
    audit_skips_for_tests(true);
    let caught = catch_unwind(AssertUnwindSafe(|| {
        run_once(&alloc, &mut parsed.program, sem, &mut group);
    }));
    audit_skips_for_tests(false);
    assert!(caught.is_err(), "a stale code-text record went unseen");
}

#[test]
fn the_skip_audit_lets_a_stale_record_pass_when_no_fold_depends_on_it() {
    forget_code_text_record();
    let alloc = Allocator::default();
    let source = "Function(source)();\nconsole.log(f(\"cba\"));\n";
    let mut parsed = parse_program(&alloc, source);
    let sem = build_scoping(&parsed.program);
    let mut group = PassGroup::from_ctors(&[boxed], options());
    run_once(&alloc, &mut parsed.program, sem, &mut group);
    parsed.program.body.remove(0);
    let sem = build_scoping(&parsed.program);
    let mut group = PassGroup::from_ctors(&[boxed], options());
    audit_skips_for_tests(true);
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        run_once(&alloc, &mut parsed.program, sem, &mut group);
    }));
    audit_skips_for_tests(false);
    assert!(
        outcome.is_ok(),
        "a stale record with nothing to fold was flagged"
    );
}
