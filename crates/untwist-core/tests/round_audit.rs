use std::cell::Cell;
use std::rc::Rc;

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use untwist_core::parse::parse_program;
use untwist_core::pass::rounds::audit_rounds_for_tests;
use untwist_core::pass::{
    run_to_fixpoint, Cx, Note, NoteKind, Pass, PassGroup, PassOptions, RunReport,
};
use untwist_core::semantic::build_scoping;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Repeat {
    Armed,
    Changes,
}

struct Answers {
    exits: Rc<Cell<u32>>,
    repeat: Repeat,
    inserts: fn(usize) -> Vec<(usize, Note)>,
    asked_at: usize,
}

fn noted(at: usize, message: &str) -> (usize, Note) {
    let note = Note {
        pass: "answers",
        kind: NoteKind::Refusal,
        message: message.to_string(),
        span: None,
    };
    (at, note)
}

fn exact(at: usize) -> Vec<(usize, Note)> {
    vec![noted(at, "armed"), noted(at + 1, "late")]
}

impl<'a> Pass<'a> for Answers {
    fn name(&self) -> &'static str {
        "answers"
    }

    fn exit_program(&mut self, _program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        let exits = self.exits.get() + 1;
        self.exits.set(exits);
        if exits == 1 {
            self.asked_at = cx.notes.len();
            cx.request_answerable_round();
        } else {
            cx.note("armed", None);
        }
        cx.note("seen", None);
        if exits > 1 {
            cx.note("late", None);
        }
    }

    fn exit_expression(&mut self, expr: &mut Expression<'a>, cx: &mut Cx<'a, '_>) {
        let Expression::NumericLiteral(number) = expr else {
            return;
        };
        if self.repeat == Repeat::Changes && self.exits.get() == 1 && number.value == 1.0 {
            number.value = 2.0;
            number.raw = None;
            cx.changed();
        }
    }

    fn answer_round(
        &mut self,
        _program: &Program<'a>,
        _scoping: &Scoping,
        _opts: &PassOptions,
    ) -> Option<Vec<(usize, Note)>> {
        Some((self.inserts)(self.asked_at))
    }
}

struct FirstOnly {
    seen: bool,
}

impl<'a> Pass<'a> for FirstOnly {
    fn name(&self) -> &'static str {
        "first-only"
    }

    fn enter_program(&mut self, _program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        if !std::mem::replace(&mut self.seen, true) {
            cx.note("once", None);
        }
    }
}

fn audited(repeat: Repeat, inserts: fn(usize) -> Vec<(usize, Note)>) -> (RunReport, u32) {
    audit_rounds_for_tests(true);
    let alloc = Box::leak(Box::new(Allocator::default()));
    let mut parsed = parse_program(alloc, "1;");
    let sem = build_scoping(&parsed.program);
    let exits = Rc::new(Cell::new(0));
    let pass = Answers {
        exits: Rc::clone(&exits),
        repeat,
        inserts,
        asked_at: 0,
    };
    let passes: Vec<Box<dyn Pass<'static> + 'static>> =
        vec![Box::new(FirstOnly { seen: false }), Box::new(pass)];
    let mut group = PassGroup::new(passes, PassOptions::default());
    let (_sem, report) = run_to_fixpoint(alloc, &mut parsed.program, sem, &mut group);
    (report, exits.get())
}

#[test]
fn the_round_audit_runs_the_answered_repeat_and_accepts_an_exact_answer() {
    let (report, exits) = audited(Repeat::Armed, exact);
    assert_eq!(exits, 2);
    assert_eq!(report.iterations, 2);
    let messages: Vec<&str> = report.notes.iter().map(|n| n.message.as_str()).collect();
    assert_eq!(messages, ["once", "seen", "armed", "late"]);
}

#[test]
#[should_panic(expected = "round audit")]
fn the_round_audit_catches_an_answer_that_drops_a_note() {
    audited(Repeat::Armed, |at| vec![noted(at, "armed")]);
}

#[test]
#[should_panic(expected = "round audit")]
fn the_round_audit_catches_an_answer_that_reorders_new_notes() {
    audited(Repeat::Armed, |at| {
        vec![noted(at, "late"), noted(at + 1, "armed")]
    });
}

#[test]
#[should_panic(expected = "round audit")]
fn the_round_audit_catches_an_answer_whose_repeat_changes_the_program() {
    audited(Repeat::Changes, exact);
}
