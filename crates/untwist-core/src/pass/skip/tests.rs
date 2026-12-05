use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard, PoisonError};

use oxc_allocator::Allocator;
use oxc_ast::ast::{Expression, NumberBase, Program};
use oxc_span::GetSpan;

use super::{audit_skips_for_tests, expression_generation, open, statement_generation};
use crate::parse::parse_program;
use crate::pass::interest::{ExpressionKind, ExpressionVariants, StatementKind};
use crate::pass::{
    edited, run_once, Carried, Cx, Facts, KindSet, Note, Pass, PassGroup, PassOptions, Watch,
};
use crate::semantic::{build_scoping, Semantics};

static AUDIT: Mutex<()> = Mutex::new(());

fn audited() -> MutexGuard<'static, ()> {
    let guard = AUDIT.lock().unwrap_or_else(PoisonError::into_inner);
    audit_skips_for_tests(true);
    guard
}

fn unaudited() -> MutexGuard<'static, ()> {
    let guard = AUDIT.lock().unwrap_or_else(PoisonError::into_inner);
    audit_skips_for_tests(false);
    guard
}

#[derive(Clone, Default)]
struct Probe {
    runs: Rc<Cell<u32>>,
    state: Rc<Cell<u64>>,
}

struct NoteZeros {
    probe: Probe,
    watch: Watch,
    reads_defer: bool,
    defers: bool,
    carries: bool,
}

impl NoteZeros {
    fn boxed<'a>(probe: &Probe, watch: Watch) -> Box<dyn Pass<'a> + 'a> {
        Box::new(Self {
            probe: probe.clone(),
            watch,
            reads_defer: false,
            defers: false,
            carries: false,
        })
    }
}

impl<'a> Pass<'a> for NoteZeros {
    fn name(&self) -> &'static str {
        "note-zeros"
    }

    fn watch(&self) -> Watch {
        self.watch
    }

    fn carried(&self) -> Carried {
        match self.carries {
            true => Carried::new(vec![self.probe.state.get()]),
            false => Carried::default(),
        }
    }

    fn carry(&mut self, carried: &Carried) {
        if let Some(value) = carried.values().first() {
            self.probe.state.set(*value);
        }
    }

    fn enter_program(&mut self, _program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        self.probe.runs.set(self.probe.runs.get() + 1);
        if self.carries {
            self.probe.state.set(self.probe.state.get() + 1);
        }
        if self.defers {
            cx.defer();
        }
        if self.reads_defer && cx.defer_disabled() {
            cx.note("defer is off", None);
        }
    }

    fn exit_expression(&mut self, expr: &mut Expression<'a>, cx: &mut Cx<'a, '_>) {
        if let Expression::NumericLiteral(literal) = expr {
            if literal.value == 0.0 {
                cx.note("zero", Some(literal.span));
            }
        }
    }
}

struct BumpOnes {
    watch: Watch,
}

impl<'a> Pass<'a> for BumpOnes {
    fn name(&self) -> &'static str {
        "bump-ones"
    }

    fn watch(&self) -> Watch {
        self.watch
    }

    fn exit_expression(&mut self, expr: &mut Expression<'a>, cx: &mut Cx<'a, '_>) {
        let Expression::NumericLiteral(literal) = &*expr else {
            return;
        };
        if literal.value != 1.0 {
            return;
        }
        let span = expr.span();
        *expr = Expression::new_numeric_literal(span, 2.0, None, NumberBase::Decimal, &*cx);
        cx.changed();
    }
}

const PROGRAM: Watch = Watch::Program(Facts::NONE);

const SOURCE: &str = "var a = 0, b = 1; f(a + 0);";

fn once<'a>(
    alloc: &'a Allocator,
    program: &mut Program<'a>,
    sem: Semantics,
    passes: Vec<Box<dyn Pass<'a> + 'a>>,
    defer_disabled: bool,
) -> (Semantics, Vec<Note>, bool) {
    let mut group = PassGroup::new(passes, PassOptions::default());
    group.set_defer_disabled(defer_disabled);
    let (sem, report) = run_once(alloc, program, sem, &mut group);
    (sem, report.notes, group.deferred_pending())
}

fn zeros<'a>(probe: &Probe, watch: Watch) -> Vec<Box<dyn Pass<'a> + 'a>> {
    vec![NoteZeros::boxed(probe, watch)]
}

#[test]
fn a_watched_pass_is_skipped_at_an_unchanged_program_and_replays_its_notes() {
    let _audit = unaudited();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, SOURCE);
    let _scope = open(&parsed.program);
    let probe = Probe::default();
    let sem = build_scoping(&parsed.program);
    let (sem, first, _) = once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, PROGRAM),
        false,
    );
    let (_, second, _) = once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, PROGRAM),
        false,
    );
    assert_eq!(probe.runs.get(), 1);
    assert_eq!(first.len(), 2);
    assert_eq!(first, second);
}

#[test]
fn a_pass_that_never_opted_in_always_runs() {
    let _audit = unaudited();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, SOURCE);
    let _scope = open(&parsed.program);
    let probe = Probe::default();
    let sem = build_scoping(&parsed.program);
    let (sem, _, _) = once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, Watch::Never),
        false,
    );
    once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, Watch::Never),
        false,
    );
    assert_eq!(probe.runs.get(), 2);
}

#[test]
fn nothing_is_skipped_outside_a_skip_scope() {
    let _audit = unaudited();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, SOURCE);
    let probe = Probe::default();
    let sem = build_scoping(&parsed.program);
    let (sem, _, _) = once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, PROGRAM),
        false,
    );
    once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, PROGRAM),
        false,
    );
    assert_eq!(probe.runs.get(), 2);
}

#[test]
fn an_edit_between_runs_makes_the_pass_run_again() {
    let _audit = unaudited();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, SOURCE);
    let _scope = open(&parsed.program);
    let probe = Probe::default();
    let sem = build_scoping(&parsed.program);
    let (sem, _, _) = once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, PROGRAM),
        false,
    );
    let bump: Vec<Box<dyn Pass<'_>>> = vec![Box::new(BumpOnes { watch: PROGRAM })];
    let (sem, _, _) = once(&alloc, &mut parsed.program, sem, bump, false);
    once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, PROGRAM),
        false,
    );
    assert_eq!(probe.runs.get(), 2);
}

#[test]
fn a_stage_edit_counted_with_edited_makes_the_pass_run_again() {
    let _audit = unaudited();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, SOURCE);
    let _scope = open(&parsed.program);
    let probe = Probe::default();
    let sem = build_scoping(&parsed.program);
    let (sem, _, _) = once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, PROGRAM),
        false,
    );
    parsed.program.body.pop();
    edited();
    once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, PROGRAM),
        false,
    );
    assert_eq!(probe.runs.get(), 2);
}

#[test]
fn a_skip_replays_carried_state_and_requests() {
    let _audit = unaudited();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, SOURCE);
    let _scope = open(&parsed.program);
    let probe = Probe::default();
    let watched = |probe: &Probe| -> Vec<Box<dyn Pass<'_>>> {
        vec![Box::new(NoteZeros {
            probe: probe.clone(),
            watch: PROGRAM,
            reads_defer: false,
            defers: true,
            carries: true,
        })]
    };
    let sem = build_scoping(&parsed.program);
    let (sem, _, deferred) = once(&alloc, &mut parsed.program, sem, watched(&probe), false);
    assert!(deferred);
    assert_eq!(probe.state.get(), 1);
    probe.state.set(0);
    let (sem, _, deferred) = once(&alloc, &mut parsed.program, sem, watched(&probe), false);
    assert_eq!((probe.runs.get(), probe.state.get()), (1, 1));
    assert!(deferred);
    let (_, _, _) = once(&alloc, &mut parsed.program, sem, watched(&probe), false);
    assert_eq!((probe.runs.get(), probe.state.get()), (2, 2));
}

#[test]
fn a_declared_fact_that_changed_makes_the_pass_run_again() {
    let _audit = unaudited();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, SOURCE);
    let _scope = open(&parsed.program);
    let probe = Probe::default();
    let reads = |probe: &Probe| -> Vec<Box<dyn Pass<'_>>> {
        vec![Box::new(NoteZeros {
            probe: probe.clone(),
            watch: Watch::Program(Facts::DEFER),
            reads_defer: true,
            defers: false,
            carries: false,
        })]
    };
    let sem = build_scoping(&parsed.program);
    let (sem, _, _) = once(&alloc, &mut parsed.program, sem, reads(&probe), false);
    let (_, notes, _) = once(&alloc, &mut parsed.program, sem, reads(&probe), true);
    assert_eq!(probe.runs.get(), 2);
    assert!(notes.iter().any(|note| note.message == "defer is off"));
}

fn audit_panics(run: impl FnOnce()) -> String {
    let caught = catch_unwind(AssertUnwindSafe(run)).expect_err("the skip audit must panic");
    caught.downcast_ref::<String>().cloned().unwrap_or_default()
}

#[test]
fn the_audit_catches_a_fact_the_watch_left_out() {
    let _audit = audited();
    let message = audit_panics(|| {
        let alloc = Allocator::default();
        let mut parsed = parse_program(&alloc, SOURCE);
        let _scope = open(&parsed.program);
        let probe = Probe::default();
        let wrong = |probe: &Probe| -> Vec<Box<dyn Pass<'_>>> {
            vec![Box::new(NoteZeros {
                probe: probe.clone(),
                watch: PROGRAM,
                reads_defer: true,
                defers: false,
                carries: false,
            })]
        };
        let sem = build_scoping(&parsed.program);
        let (sem, _, _) = once(&alloc, &mut parsed.program, sem, wrong(&probe), false);
        once(&alloc, &mut parsed.program, sem, wrong(&probe), true);
    });
    audit_skips_for_tests(false);
    assert!(message.contains("note-zeros"), "{message}");
}

#[test]
fn the_audit_catches_state_the_watch_does_not_cover() {
    let _audit = audited();
    let message = audit_panics(|| {
        let alloc = Allocator::default();
        let mut parsed = parse_program(&alloc, SOURCE);
        let _scope = open(&parsed.program);
        let probe = Probe::default();
        let sem = build_scoping(&parsed.program);
        let (sem, _, _) = once(
            &alloc,
            &mut parsed.program,
            sem,
            zeros(&probe, PROGRAM),
            false,
        );
        probe.state.set(9);
        let hidden: Vec<Box<dyn Pass<'_>>> = vec![Box::new(HiddenState(Rc::clone(&probe.state)))];
        once(&alloc, &mut parsed.program, sem, hidden, false);
    });
    audit_skips_for_tests(false);
    assert!(message.contains("hidden-state"), "{message}");
}

struct HiddenState(Rc<Cell<u64>>);

impl<'a> Pass<'a> for HiddenState {
    fn name(&self) -> &'static str {
        "note-zeros"
    }

    fn watch(&self) -> Watch {
        PROGRAM
    }

    fn enter_program(&mut self, _program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        if self.0.get() > 0 {
            cx.note("hidden-state", None);
        }
    }

    fn exit_expression(&mut self, expr: &mut Expression<'a>, cx: &mut Cx<'a, '_>) {
        if let Expression::NumericLiteral(literal) = expr {
            if literal.value == 0.0 {
                cx.note("zero", Some(literal.span));
            }
        }
    }
}

#[test]
fn the_audit_passes_a_correct_watch() {
    let _audit = audited();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, SOURCE);
    let _scope = open(&parsed.program);
    let probe = Probe::default();
    let sem = build_scoping(&parsed.program);
    let (sem, _, _) = once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, PROGRAM),
        false,
    );
    once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, PROGRAM),
        false,
    );
    audit_skips_for_tests(false);
    assert_eq!(probe.runs.get(), 2);
}

#[test]
fn the_audit_catches_a_stage_edit_that_does_not_move_the_edit_count() {
    let _audit = audited();
    let message = audit_panics(|| {
        let alloc = Allocator::default();
        let mut parsed = parse_program(&alloc, SOURCE);
        let _scope = open(&parsed.program);
        let probe = Probe::default();
        let sem = build_scoping(&parsed.program);
        let (sem, _, _) = once(
            &alloc,
            &mut parsed.program,
            sem,
            zeros(&probe, Watch::Never),
            false,
        );
        parsed.program.body.pop();
        once(
            &alloc,
            &mut parsed.program,
            sem,
            zeros(&probe, Watch::Never),
            false,
        );
    });
    audit_skips_for_tests(false);
    assert!(message.contains("outside a pass group"), "{message}");
}

#[test]
fn the_audit_accepts_a_stage_edit_that_moves_the_edit_count() {
    let _audit = audited();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, SOURCE);
    let _scope = open(&parsed.program);
    let probe = Probe::default();
    let sem = build_scoping(&parsed.program);
    let (sem, _, _) = once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, Watch::Never),
        false,
    );
    parsed.program.body.pop();
    edited();
    once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, Watch::Never),
        false,
    );
    audit_skips_for_tests(false);
    assert_eq!(probe.runs.get(), 2);
}

fn kinds_watch() -> Watch {
    let kinds = KindSet::expressions(ExpressionVariants::of(&[ExpressionKind::NumericLiteral]));
    Watch::Kinds {
        kinds,
        facts: Facts::NONE,
    }
}

#[test]
fn a_tracked_edit_moves_its_own_kind_and_its_ancestors_only() {
    let _audit = unaudited();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, "f(1 + 3);");
    let numbers = expression_generation(ExpressionKind::NumericLiteral);
    let binaries = expression_generation(ExpressionKind::BinaryExpression);
    let calls = expression_generation(ExpressionKind::CallExpression);
    let statements = statement_generation(StatementKind::ExpressionStatement);
    let objects = expression_generation(ExpressionKind::ObjectExpression);
    let returns = statement_generation(StatementKind::ReturnStatement);
    let sem = build_scoping(&parsed.program);
    let bump: Vec<Box<dyn Pass<'_>>> = vec![Box::new(BumpOnes {
        watch: kinds_watch(),
    })];
    once(&alloc, &mut parsed.program, sem, bump, false);
    assert_ne!(
        expression_generation(ExpressionKind::NumericLiteral),
        numbers
    );
    assert_ne!(
        expression_generation(ExpressionKind::BinaryExpression),
        binaries
    );
    assert_ne!(expression_generation(ExpressionKind::CallExpression), calls);
    assert_ne!(
        statement_generation(StatementKind::ExpressionStatement),
        statements
    );
    assert_eq!(
        expression_generation(ExpressionKind::ObjectExpression),
        objects
    );
    assert_eq!(
        statement_generation(StatementKind::ReturnStatement),
        returns
    );
}

#[test]
fn an_untracked_edit_moves_every_kind() {
    let _audit = unaudited();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, "f(1 + 3);");
    let objects = expression_generation(ExpressionKind::ObjectExpression);
    let returns = statement_generation(StatementKind::ReturnStatement);
    let sem = build_scoping(&parsed.program);
    let bump: Vec<Box<dyn Pass<'_>>> = vec![Box::new(BumpOnes { watch: PROGRAM })];
    once(&alloc, &mut parsed.program, sem, bump, false);
    assert_ne!(
        expression_generation(ExpressionKind::ObjectExpression),
        objects
    );
    assert_ne!(
        statement_generation(StatementKind::ReturnStatement),
        returns
    );
}

#[test]
fn a_kinds_watch_is_skipped_at_an_unchanged_program() {
    let _audit = unaudited();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, SOURCE);
    let _scope = open(&parsed.program);
    let probe = Probe::default();
    let sem = build_scoping(&parsed.program);
    let (sem, first, _) = once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, kinds_watch()),
        false,
    );
    let (_, second, _) = once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, kinds_watch()),
        false,
    );
    assert_eq!(probe.runs.get(), 1);
    assert_eq!(first, second);
}

#[cfg(feature = "test-hooks")]
#[test]
fn the_full_rounds_mutant_runs_every_watched_pass() {
    let _audit = unaudited();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, SOURCE);
    let _scope = open(&parsed.program);
    let probe = Probe::default();
    let sem = build_scoping(&parsed.program);
    crate::pass::full_rounds_for_tests(true);
    let (sem, _, _) = once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, PROGRAM),
        false,
    );
    once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, PROGRAM),
        false,
    );
    crate::pass::full_rounds_for_tests(false);
    assert_eq!(probe.runs.get(), 2);
}

#[cfg(feature = "test-hooks")]
#[test]
fn a_skipped_traversal_is_logged_as_skipped() {
    let _audit = unaudited();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, SOURCE);
    let _scope = open(&parsed.program);
    let probe = Probe::default();
    let sem = build_scoping(&parsed.program);
    crate::pass::take_work_for_tests();
    let (sem, _, _) = once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, PROGRAM),
        false,
    );
    once(
        &alloc,
        &mut parsed.program,
        sem,
        zeros(&probe, PROGRAM),
        false,
    );
    let skipped: Vec<bool> = crate::pass::take_work_for_tests()
        .iter()
        .map(|traversal| traversal.skipped)
        .collect();
    assert_eq!(skipped, [false, true]);
}

#[test]
fn a_violation_found_by_a_forced_audit_panics_so_tests_can_catch_it() {
    let _audit = audited();
    let caught = catch_unwind(|| super::violation("found".to_string()));
    audit_skips_for_tests(false);
    assert!(caught.is_err());
}
