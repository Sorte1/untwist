use oxc_ast::ast::{Expression, Program, Statement};
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_span::{GetSpan, Span};
use untwist_core::pass::memo::{self, Recall};

use super::{address, collected, find_stamped, Collector, Stamped, StampedFn};

const STAMPED_MEMO: &str = "stamp::find_stamped";

#[derive(Clone)]
pub(super) struct Remembered {
    pub(super) statements: Vec<(usize, Span)>,
    pub(super) incomplete: bool,
}

pub fn find_stamped_remembered<'p>(program: &'p Program<'p>) -> Stamped<'p> {
    match memo::recall::<Remembered>(STAMPED_MEMO, program) {
        Recall::Bypass => find_stamped(program),
        Recall::Miss(key) => {
            let (stamped, remembered) = collected(program);
            memo::keep(STAMPED_MEMO, key, program, remembered);
            stamped
        }
        Recall::Hit(remembered) => {
            let stamped = rebuilt(program, &remembered).unwrap_or_else(|| find_stamped(program));
            if memo::auditing() {
                memo::check(STAMPED_MEMO, same(&stamped, &find_stamped(program)));
            }
            stamped
        }
    }
}

fn rebuilt<'p>(program: &'p Program<'p>, remembered: &Remembered) -> Option<Stamped<'p>> {
    let mut guided = Guided {
        targets: &remembered.statements,
        found: Vec::with_capacity(remembered.statements.len()),
    };
    guided.visit_program(program);
    let in_order = guided
        .found
        .iter()
        .map(|statement| address(statement))
        .eq(remembered.statements.iter().map(|(at, _)| *at));
    if !in_order {
        return None;
    }
    let mut collector = Collector::default();
    for statement in guided.found {
        if !collector.take(statement) {
            return None;
        }
    }
    collector.incomplete = remembered.incomplete;
    Some(collector.finish(program))
}

struct Guided<'t, 'p> {
    targets: &'t [(usize, Span)],
    found: Vec<&'p Statement<'p>>,
}

impl Guided<'_, '_> {
    fn encloses(&self, here: usize, span: Span) -> bool {
        self.found.len() < self.targets.len()
            && self.targets.iter().any(|(at, target)| {
                *at != here && span.start <= target.start && target.end <= span.end
            })
    }
}

impl<'p> VisitJs<'p> for Guided<'_, 'p> {
    fn visit_statement(&mut self, it: &Statement<'p>) {
        let here = address(it);
        if self.targets.iter().any(|(at, _)| *at == here) {
            let statement: &'p Statement<'p> = self.alloc(it);
            self.found.push(statement);
        }
        if self.encloses(here, it.span()) {
            walk_js::walk_statement(self, it);
        }
    }

    fn visit_expression(&mut self, it: &Expression<'p>) {
        if self.encloses(0, it.span()) {
            walk_js::walk_expression(self, it);
        }
    }
}

fn same_entries(left: &[StampedFn<'_>], right: &[StampedFn<'_>]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right).all(|(left, right)| {
            left.name == right.name
                && left.number == right.number
                && left.statement == right.statement
                && std::ptr::eq(left.function, right.function)
                && left.symbol == right.symbol
        })
}

fn same(left: &Stamped<'_>, right: &Stamped<'_>) -> bool {
    same_entries(&left.arrays, &right.arrays)
        && same_entries(&left.decoders, &right.decoders)
        && left.incomplete == right.incomplete
        && left.top_level.sorted == right.top_level.sorted
        && left.top_level.strict == right.top_level.strict
}
