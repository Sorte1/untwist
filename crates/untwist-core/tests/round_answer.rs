use std::cell::Cell;
use std::rc::Rc;

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use untwist_core::parse::parse_program;
use untwist_core::pass::rounds::audit_rounds_for_tests;
use untwist_core::pass::{
    run_to_fixpoint, run_to_fixpoint_noting_last, Cx, Note, NoteKind, Pass, PassGroup, PassOptions,
    RunReport,
};
use untwist_core::print::{print, PrintStyle};
use untwist_core::semantic::build_scoping;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    Exact,
    None,
    HidesTheArmedNote,
    PlainRequestToo,
}

struct AsksAnswerably {
    name: &'static str,
    exits: Rc<Cell<u32>>,
    answer: Answer,
    asked_at: Option<usize>,
}

fn note(pass: &'static str, message: &str) -> Note {
    Note {
        pass,
        kind: NoteKind::Refusal,
        message: message.to_string(),
        span: None,
    }
}

impl<'a> Pass<'a> for AsksAnswerably {
    fn name(&self) -> &'static str {
        self.name
    }

    fn exit_program(&mut self, _program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        let exits = self.exits.get() + 1;
        self.exits.set(exits);
        if exits == 1 {
            self.asked_at = Some(cx.notes.len());
            cx.request_answerable_round();
            if self.answer == Answer::PlainRequestToo {
                cx.request_round();
            }
        } else {
            cx.note("armed", None);
        }
        cx.note("seen", None);
    }

    fn answer_round(
        &mut self,
        _program: &Program<'a>,
        _scoping: &Scoping,
        _opts: &PassOptions,
    ) -> Option<Vec<(usize, Note)>> {
        let at = self.asked_at?;
        match self.answer {
            Answer::Exact | Answer::PlainRequestToo => Some(vec![(at, note(self.name, "armed"))]),
            Answer::HidesTheArmedNote => Some(Vec::new()),
            Answer::None => None,
        }
    }
}

fn asker(name: &'static str, answer: Answer) -> (Box<AsksAnswerably>, Rc<Cell<u32>>) {
    let exits = Rc::new(Cell::new(0));
    let pass = AsksAnswerably {
        name,
        exits: Rc::clone(&exits),
        answer,
        asked_at: None,
    };
    (Box::new(pass), exits)
}

fn run_group(passes: Vec<Box<dyn Pass<'static> + 'static>>) -> (String, RunReport) {
    audit_rounds_for_tests(false);
    let alloc = Box::leak(Box::new(Allocator::default()));
    let mut parsed = parse_program(alloc, "1;");
    let sem = build_scoping(&parsed.program);
    let mut group = PassGroup::new(passes, PassOptions::default());
    let (_sem, report) = run_to_fixpoint(alloc, &mut parsed.program, sem, &mut group);
    (print(&parsed.program, PrintStyle::Pretty), report)
}

fn run(answer: Answer) -> (String, RunReport, u32) {
    let (pass, exits) = asker("asks-answerably", answer);
    let (out, report) = run_group(vec![pass]);
    (out, report, exits.get())
}

fn messages(report: &RunReport) -> Vec<&str> {
    report.notes.iter().map(|n| n.message.as_str()).collect()
}

#[test]
fn an_answered_round_counts_as_an_iteration_without_a_traversal() {
    let (out, report, exits) = run(Answer::Exact);
    assert_eq!(out, "1;");
    assert_eq!(exits, 1);
    assert_eq!(report.iterations, 2);
    assert_eq!(report.iteration_elapsed.len(), 2);
    assert_eq!(report.total_changes, 0);
    assert!(report.converged());
    assert_eq!(messages(&report), ["seen", "armed"]);
}

#[test]
fn an_answer_gives_the_notes_the_repeat_would_give() {
    let (_, answered, _) = run(Answer::Exact);
    let (_, repeated, exits) = run(Answer::None);
    assert_eq!(exits, 2);
    assert_eq!(answered.iterations, repeated.iterations);
    assert_eq!(answered.notes, repeated.notes);
}

#[test]
fn a_plain_request_in_the_same_traversal_still_repeats() {
    let (_, report, exits) = run(Answer::PlainRequestToo);
    assert_eq!(exits, 2);
    assert_eq!(report.iterations, 2);
}

#[test]
fn two_answerable_askers_in_one_traversal_repeat() {
    let (first, first_exits) = asker("first-asker", Answer::Exact);
    let (second, second_exits) = asker("second-asker", Answer::Exact);
    let (_, report) = run_group(vec![first, second]);
    assert_eq!((first_exits.get(), second_exits.get()), (2, 2));
    assert_eq!(report.iterations, 2);
}

#[test]
fn a_round_is_answered_only_when_the_next_iteration_is_not_the_last() {
    let (pass, exits) = asker("asks-answerably", Answer::HidesTheArmedNote);
    audit_rounds_for_tests(false);
    let alloc = Box::leak(Box::new(Allocator::default()));
    let mut parsed = parse_program(alloc, "1;");
    let sem = build_scoping(&parsed.program);
    let opts = PassOptions {
        max_iterations: Some(2),
        ..PassOptions::default()
    };
    let mut group = PassGroup::new(vec![pass], opts);
    let (_sem, report) = run_to_fixpoint(alloc, &mut parsed.program, sem, &mut group);
    assert_eq!(exits.get(), 2);
    assert_eq!(report.iterations, 2);
}

#[test]
fn a_run_that_keeps_its_last_notes_repeats_instead_of_answering() {
    let (pass, exits) = asker("asks-answerably", Answer::HidesTheArmedNote);
    audit_rounds_for_tests(false);
    let alloc = Box::leak(Box::new(Allocator::default()));
    let mut parsed = parse_program(alloc, "1;");
    let sem = build_scoping(&parsed.program);
    let mut group = PassGroup::new(vec![pass], PassOptions::default());
    let (_sem, report, last) =
        run_to_fixpoint_noting_last(alloc, &mut parsed.program, sem, &mut group);
    assert_eq!(exits.get(), 2);
    assert_eq!(report.iterations, 2);
    let last: Vec<String> = last.unwrap().into_iter().map(|n| n.message).collect();
    assert_eq!(last, ["armed", "seen"]);
}
