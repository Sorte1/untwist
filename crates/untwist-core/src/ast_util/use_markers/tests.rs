use oxc_allocator::Allocator;
use oxc_ast::ast::{Program, Statement};
use oxc_parser::Parser;
use oxc_span::SourceType;

use super::*;

fn with_program(source: &str, check: impl FnOnce(&Program<'_>)) {
    let alloc = Allocator::default();
    let parsed = Parser::new(&alloc, source, SourceType::cjs()).parse();
    assert!(parsed.diagnostics.is_empty(), "{source}");
    check(&parsed.program);
}

fn placed(count: u32) -> Naming {
    forget();
    let naming = Naming::enter("mark");
    for number in 0..count {
        assert_eq!(place(), number);
    }
    naming
}

fn drop_as_dead(source: &str) {
    with_program(source, |program| {
        for statement in &program.body {
            Held::in_statement(Some(statement)).dropped_as_dead();
        }
    });
}

fn statement_of(source: &str, check: impl FnOnce(&Statement<'_>)) {
    with_program(source, |program| check(&program.body[0]));
}

#[test]
fn nothing_placed_is_settled() {
    let _naming = placed(0);
    assert!(!unsettled(&["other(0)"]));
    assert!(!shown_in("other(0)"));
}

#[test]
fn a_name_that_shows_is_unsettled_whatever_the_ledger_holds() {
    let _naming = placed(0);
    assert!(unsettled(&["", "mark(0)"]));
    assert!(shown_in("mark(0)"));
}

#[test]
fn a_ledger_emptied_by_a_second_discard_does_not_hide_a_marker() {
    let _naming = placed(1);
    round_discarded();
    assert!(unsettled(&["mark(0)"]));
    assert!(shown_in("mark(0)"));
}

#[test]
fn without_a_name_nothing_shows() {
    forget();
    assert!(!unsettled(&["mark(0)"]));
    assert!(!shown_in("mark(0)"));
}

#[test]
fn a_marker_nobody_dropped_is_unsettled_even_when_it_is_gone() {
    let _naming = placed(1);
    assert!(unsettled(&[""]));
}

#[test]
fn every_marker_dropped_as_dead_settles_the_guess() {
    let _naming = placed(2);
    drop_as_dead("f(mark(0)); if (x) { new (g(mark(1)))(); }");
    assert!(!unsettled(&["f()"]));
}

#[test]
fn one_marker_of_two_dropped_is_unsettled() {
    let _naming = placed(2);
    drop_as_dead("f(mark(0));");
    assert!(unsettled(&[""]));
}

#[test]
fn a_marker_still_in_a_text_is_unsettled() {
    let _naming = placed(1);
    drop_as_dead("f(mark(0));");
    assert!(unsettled(&["", "a note about mark"]));
}

#[test]
fn a_copied_marker_is_unsettled_after_one_copy_is_dropped() {
    let _naming = placed(1);
    with_program("f(mark(0)); g(mark(0));", check_copies);
    drop_as_dead("f(mark(0));");
    assert!(unsettled(&[""]));
}

#[test]
fn a_marker_seen_again_after_it_was_dropped_is_unsettled() {
    let _naming = placed(1);
    drop_as_dead("f(mark(0));");
    with_program("g(mark(0));", check_copies);
    assert!(unsettled(&[""]));
}

#[test]
fn a_marker_dropped_twice_is_unsettled() {
    let _naming = placed(1);
    drop_as_dead("f(mark(0)); g(mark(0));");
    assert!(unsettled(&[""]));
}

#[test]
fn a_marker_removed_without_a_proof_is_unsettled() {
    let _naming = placed(1);
    statement_of("template(mark(0));", removed_unproven);
    drop_as_dead("f(mark(0));");
    assert!(unsettled(&[""]));
}

#[test]
fn a_statement_without_a_marker_may_be_removed() {
    let _naming = placed(1);
    statement_of("template(other(0));", removed_unproven);
    drop_as_dead("f(mark(0));");
    assert!(!unsettled(&[""]));
}

#[test]
fn a_marker_that_lost_its_number_is_unsettled() {
    for source in ["f(mark(x));", "f(mark());", "f(mark);"] {
        let _naming = placed(1);
        drop_as_dead("f(mark(0));");
        with_program(source, check_copies);
        assert!(unsettled(&[""]), "{source}");
    }
}

#[test]
fn a_discarded_round_takes_back_its_drops_and_its_markers() {
    let _naming = placed(1);
    round_opened();
    drop_as_dead("f(mark(0));");
    place();
    round_discarded();
    assert!(unsettled(&[""]));
    drop_as_dead("f(mark(0));");
    assert!(!unsettled(&[""]));
}

#[test]
fn a_forbidden_guess_has_no_name() {
    let _naming = placed(0);
    assert_eq!(allowed_name().as_deref(), Some("mark"));
    let forbidden = Forbidden::enter();
    assert_eq!(allowed_name(), None);
    drop(forbidden);
    assert!(allowed_name().is_some());
}

#[test]
fn the_name_is_in_none_of_the_inputs() {
    let sources = ["var a = 'untwist_use';", "// untwist1_use"];
    let name = unused_name(&sources);
    assert_eq!(name, "untwist2_use");
    assert!(sources.iter().all(|source| !source.contains(&name)));
}
