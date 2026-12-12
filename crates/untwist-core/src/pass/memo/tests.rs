use oxc_allocator::Allocator;

use super::{hits_for_tests, open, reported, ENTRIES, SCOPES};
use crate::ast_util::frame_reads::reads_function_frame;
use crate::parse::parse_program;
use crate::pass::settled::edited;
use crate::semantic::build_scoping;

const SOURCE: &str = "function g() { return g.caller; } var o = { a: 1 };";

fn hits_of(act: impl FnOnce()) -> u64 {
    let before = hits_for_tests();
    act();
    hits_for_tests() - before
}

#[test]
fn an_unchanged_program_recalls_the_setters_scan() {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, SOURCE);
    let sem = build_scoping(&parsed.program);
    let _scope = open(&parsed.program);
    let first = reads_function_frame(&parsed.program, &sem.scoping);
    let hits = hits_of(|| {
        assert_eq!(reads_function_frame(&parsed.program, &sem.scoping), first);
    });
    assert_eq!(hits, 1);
}

#[test]
fn a_reported_change_is_not_recalled() {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, SOURCE);
    let sem = build_scoping(&parsed.program);
    let _scope = open(&parsed.program);
    reads_function_frame(&parsed.program, &sem.scoping);
    reported();
    let hits = hits_of(|| {
        reads_function_frame(&parsed.program, &sem.scoping);
    });
    assert_eq!(hits, 0);
}

#[test]
fn a_moved_edit_generation_is_not_recalled() {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, SOURCE);
    let sem = build_scoping(&parsed.program);
    let _scope = open(&parsed.program);
    reads_function_frame(&parsed.program, &sem.scoping);
    edited();
    let hits = hits_of(|| {
        reads_function_frame(&parsed.program, &sem.scoping);
    });
    assert_eq!(hits, 0);
}

#[test]
fn a_program_without_an_open_scope_is_never_recalled() {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, SOURCE);
    let other = parse_program(&alloc, SOURCE);
    let sem = build_scoping(&parsed.program);
    let _scope = open(&other.program);
    let hits = hits_of(|| {
        reads_function_frame(&parsed.program, &sem.scoping);
        reads_function_frame(&parsed.program, &sem.scoping);
    });
    assert_eq!(hits, 0);
}

#[test]
fn a_closed_scope_drops_its_entries() {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, SOURCE);
    let sem = build_scoping(&parsed.program);
    {
        let _scope = open(&parsed.program);
        reads_function_frame(&parsed.program, &sem.scoping);
        assert_eq!(ENTRIES.with(|entries| entries.borrow().len()), 1);
    }
    assert_eq!(ENTRIES.with(|entries| entries.borrow().len()), 0);
    let hits = hits_of(|| {
        reads_function_frame(&parsed.program, &sem.scoping);
    });
    assert_eq!(hits, 0);
}

#[test]
fn the_last_closed_scope_leaves_no_memory_held_for_the_next_input() {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, SOURCE);
    let sem = build_scoping(&parsed.program);
    {
        let _scope = open(&parsed.program);
        reads_function_frame(&parsed.program, &sem.scoping);
    }
    assert_eq!(ENTRIES.with(|entries| entries.borrow().capacity()), 0);
    assert_eq!(SCOPES.with(|scopes| scopes.borrow().capacity()), 0);
}
