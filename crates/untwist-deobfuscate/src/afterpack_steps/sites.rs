use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_span::GetSpan;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::error_text::ErrorText;

pub(super) fn step_of(expr: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let Expression::CallExpression(call) = expr.without_parentheses() else {
        return None;
    };
    let Expression::Identifier(callee) = &call.callee else {
        return None;
    };
    if call.optional || !call.arguments.is_empty() {
        return None;
    }
    scoping
        .get_reference(callee.reference_id.get()?)
        .symbol_id()
}

pub(super) fn statement_step(statement: &Statement<'_>, scoping: &Scoping) -> Option<SymbolId> {
    match statement {
        Statement::ExpressionStatement(expression) => step_of(&expression.expression, scoping),
        _ => None,
    }
}

struct Sites<'s> {
    scoping: &'s Scoping,
    printed: &'s ErrorText,
    wanted: &'s FxHashSet<SymbolId>,
    found: FxHashMap<SymbolId, Found>,
}

#[derive(Default)]
struct Found {
    discarded: usize,
    quoted: usize,
}

pub(super) struct Droppable {
    pub(super) wholly: FxHashSet<SymbolId>,
    pub(super) partly: FxHashSet<SymbolId>,
}

impl Sites<'_> {
    fn count(&mut self, symbol: Option<SymbolId>, quoted: bool) {
        if let Some(symbol) = symbol.filter(|symbol| self.wanted.contains(symbol)) {
            let found = self.found.entry(symbol).or_default();
            found.discarded += 1;
            found.quoted += usize::from(quoted);
        }
    }
}

impl<'a> Visit<'a> for Sites<'_> {
    fn visit_statements(&mut self, it: &AVec<'a, Statement<'a>>) {
        for statement in it {
            self.count(statement_step(statement, self.scoping), false);
        }
        walk::walk_statements(self, it);
    }

    fn visit_sequence_expression(&mut self, it: &SequenceExpression<'a>) {
        if let Some((_, leading)) = it.expressions.split_last() {
            for expr in leading {
                let quoted = self.printed.prints(expr.span());
                self.count(step_of(expr, self.scoping), quoted);
            }
        }
        walk::walk_sequence_expression(self, it);
    }
}

pub(super) fn droppable(
    program: &Program<'_>,
    scoping: &Scoping,
    wanted: &FxHashSet<SymbolId>,
    printed: &ErrorText,
) -> Droppable {
    let mut sites = Sites {
        scoping,
        printed,
        wanted,
        found: FxHashMap::default(),
    };
    sites.visit_program(program);
    let (partly, wholly) = wanted
        .iter()
        .filter_map(|symbol| {
            let unread = Found::default();
            let found = sites.found.get(symbol).unwrap_or(&unread);
            let every = scoping.get_resolved_reference_ids(*symbol).len();
            (found.discarded == every).then_some((*symbol, found.quoted > 0))
        })
        .partition::<Vec<_>, _>(|(_, quoted)| *quoted);
    let symbols = |found: Vec<(SymbolId, bool)>| found.into_iter().map(|(s, _)| s).collect();
    Droppable {
        wholly: symbols(wholly),
        partly: symbols(partly),
    }
}
