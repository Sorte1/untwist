use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use untwist_core::pass::edited;
use untwist_core::pass::memo::{open, stale_memo_keys_for_tests};
use untwist_core::semantic::build_scoping;
use untwist_rename::library::audit::{audit_names_for_tests, quiet_hits_for_tests};
use untwist_rename::library::match_program;

const SOURCE: &str = "function f(a) { return a + 1; } f(2); 'plain';";

#[test]
#[should_panic(expected = "names audit")]
fn the_names_audit_catches_a_quiet_reuse_after_an_edit() {
    audit_names_for_tests(true);
    stale_memo_keys_for_tests(true);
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
    assert!(quiet_hits_for_tests() > before);
}
