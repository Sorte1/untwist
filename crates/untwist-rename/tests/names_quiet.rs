use std::sync::Mutex;

use oxc_allocator::Allocator;
use oxc_str::Ident;
use untwist_core::ast_util::rename::Renames;
use untwist_core::ast_util::shorthand::rewrites;
use untwist_core::parse::parse_program;
use untwist_core::pass::edited;
use untwist_core::pass::memo::open;
use untwist_core::semantic::build_scoping;
use untwist_rename::library::audit::{audit_names_for_tests, quiet_hits_for_tests};
use untwist_rename::library::cache::{quiet, renamed};
use untwist_rename::library::match_program;
use untwist_rename::plan::RenamePlan;

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

const SOURCE: &str = "function f(a) { return a + 1; } f(2); 'plain';";

#[test]
fn an_unchanged_program_reuses_the_match_without_a_walk() {
    audit_names_for_tests(true);
    let _serial = serial();
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, SOURCE);
    let sem = build_scoping(&parsed.program);
    let _scope = open(&parsed.program);
    match_program(&parsed.program, &sem.scoping);
    let before = quiet_hits_for_tests();
    match_program(&parsed.program, &sem.scoping);
    assert_eq!(quiet_hits_for_tests(), before + 1);
}

#[test]
fn an_edit_ends_the_quiet_reuse() {
    let _serial = serial();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, SOURCE);
    let sem = build_scoping(&parsed.program);
    let _scope = open(&parsed.program);
    match_program(&parsed.program, &sem.scoping);
    let before = quiet_hits_for_tests();
    parsed.program.body.pop();
    edited();
    let sem = build_scoping(&parsed.program);
    match_program(&parsed.program, &sem.scoping);
    assert_eq!(quiet_hits_for_tests(), before);
}

#[test]
fn a_rename_that_may_change_shapes_ends_the_quiet_reuse() {
    let _serial = serial();
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, SOURCE);
    let sem = build_scoping(&parsed.program);
    let _scope = open(&parsed.program);
    match_program(&parsed.program, &sem.scoping);
    renamed(quiet(&parsed.program), &parsed.program, 1, false);
    let before = quiet_hits_for_tests();
    match_program(&parsed.program, &sem.scoping);
    assert_eq!(quiet_hits_for_tests(), before);
}

#[test]
fn a_program_outside_a_memo_scope_is_never_reused_quietly() {
    let _serial = serial();
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, SOURCE);
    let sem = build_scoping(&parsed.program);
    match_program(&parsed.program, &sem.scoping);
    let before = quiet_hits_for_tests();
    match_program(&parsed.program, &sem.scoping);
    assert_eq!(quiet_hits_for_tests(), before);
}

#[test]
fn a_rename_that_keeps_shapes_keeps_the_quiet_reuse_across_its_traversal() {
    let _serial = serial();
    audit_names_for_tests(true);
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, SOURCE);
    let sem = build_scoping(&parsed.program);
    let _scope = open(&parsed.program);
    match_program(&parsed.program, &sem.scoping);
    renamed(quiet(&parsed.program), &parsed.program, 1, true);
    edited();
    let before = quiet_hits_for_tests();
    match_program(&parsed.program, &sem.scoping);
    assert_eq!(quiet_hits_for_tests(), before + 1);
}

#[test]
fn a_second_edit_after_a_kept_rename_ends_the_quiet_reuse() {
    let _serial = serial();
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, SOURCE);
    let sem = build_scoping(&parsed.program);
    let _scope = open(&parsed.program);
    match_program(&parsed.program, &sem.scoping);
    renamed(quiet(&parsed.program), &parsed.program, 1, true);
    edited();
    edited();
    let before = quiet_hits_for_tests();
    match_program(&parsed.program, &sem.scoping);
    assert_eq!(quiet_hits_for_tests(), before);
}

fn plan_keeps_shapes(source: &str, from: &str, to: &str) -> bool {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    let sem = build_scoping(&parsed.program);
    let symbol = sem
        .scoping
        .symbol_ids()
        .find(|symbol| sem.scoping.symbol_name(*symbol) == from)
        .expect("the program declares the binding");
    let mut plan = RenamePlan::new();
    plan.set(symbol, to.to_string());
    plan.keeps_shapes(&sem.scoping)
}

#[test]
fn renames_keep_shapes_unless_a_name_the_shapes_read_is_involved() {
    assert!(plan_keeps_shapes("var a = 1; a;", "a", "b"));
    assert!(!plan_keeps_shapes("var a = 1; a;", "a", "undefined"));
    assert!(!plan_keeps_shapes(
        "var undefined = 1; undefined;",
        "undefined",
        "b"
    ));
    assert!(!plan_keeps_shapes(
        "var __proto__ = 1; ({ __proto__ });",
        "__proto__",
        "b"
    ));
    assert!(!plan_keeps_shapes(
        "function f(arguments) { return arguments; }",
        "arguments",
        "b"
    ));
}

#[test]
fn spelling_out_a_renamed_shorthand_target_counts_as_a_rewrite() {
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, "var a; ({ a } = {});");
    let sem = build_scoping(&parsed.program);
    let symbol = sem
        .scoping
        .symbol_ids()
        .next()
        .expect("the program declares a binding");
    let mut renames = Renames::new();
    renames.insert(symbol, Ident::from_str_in("b", &&alloc));
    let before = rewrites();
    assert!(renames.apply(&mut parsed.program, &sem.scoping, &&alloc) > 0);
    assert_eq!(rewrites(), before + 1);
}
