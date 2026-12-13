use oxc_allocator::{GetAllocator, TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_span::{GetSpan, Span, SPAN};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::pass::Cx;

use super::copies;
use super::sites::{statement_step, step_of};
use crate::error_text::ErrorText;

#[derive(Clone, Copy)]
enum Position {
    Callee,
    Operand,
}

fn operand_position(parent: &Expression<'_>) -> Option<Position> {
    match parent {
        Expression::CallExpression(_) | Expression::TaggedTemplateExpression(_) => {
            Some(Position::Callee)
        }
        Expression::ChainExpression(chain) => {
            matches!(chain.expression, ChainElement::CallExpression(_)).then_some(Position::Callee)
        }
        Expression::UnaryExpression(unary) => matches!(
            unary.operator,
            UnaryOperator::Delete | UnaryOperator::Typeof
        )
        .then_some(Position::Operand),
        _ => None,
    }
}

fn is_reference(expr: &Expression<'_>) -> bool {
    matches!(
        expr.without_parentheses(),
        Expression::Identifier(_)
            | Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::PrivateFieldExpression(_)
            | Expression::ChainExpression(_)
    )
}

pub(super) struct Rewrite<'c, 'a, 'x> {
    pub(super) cx: &'c Cx<'a, 'x>,
    pub(super) steps: FxHashSet<SymbolId>,
    pub(super) partial: FxHashSet<SymbolId>,
    pub(super) declarators: FxHashSet<Span>,
    pub(super) collapse: bool,
    pub(super) changes: usize,
    position: Option<Position>,
    printed: ErrorText,
    chains: ErrorText,
}

impl<'c, 'a, 'x> Rewrite<'c, 'a, 'x> {
    pub(super) fn new(
        cx: &'c Cx<'a, 'x>,
        collapse: bool,
        printed: ErrorText,
        chains: ErrorText,
    ) -> Self {
        Rewrite {
            cx,
            steps: FxHashSet::default(),
            partial: FxHashSet::default(),
            declarators: FxHashSet::default(),
            collapse,
            changes: 0,
            position: None,
            printed,
            chains,
        }
    }

    fn is_step(&self, symbol: Option<SymbolId>) -> bool {
        symbol.is_some_and(|symbol| self.steps.contains(&symbol) || self.partial.contains(&symbol))
    }

    fn drops_step(&self, expr: &Expression<'a>) -> bool {
        let Some(symbol) = step_of(expr, self.cx.scoping()) else {
            return false;
        };
        self.steps.contains(&symbol)
            || self.partial.contains(&symbol) && !self.printed.prints(expr.span())
    }

    fn pinned(&self, value: Expression<'a>, position: Option<Position>) -> Expression<'a> {
        if position.is_none() || !is_reference(&value) {
            return value;
        }
        let zero = Expression::new_numeric_literal(SPAN, 0.0, None, NumberBase::Decimal, self.cx);
        let parts = AVec::from_array_in([zero, value], self.cx);
        Expression::new_sequence_expression(SPAN, parts, self.cx)
    }

    fn joined(&self, mut reals: Vec<Expression<'a>>, position: Option<Position>) -> Expression<'a> {
        if reals.len() == 1 {
            let only = reals.pop().expect("one value");
            return self.pinned(self.cx.unnamed_value(only), position);
        }
        let parts = AVec::from_iter_in(reals, self.cx);
        Expression::new_sequence_expression(SPAN, parts, self.cx)
    }

    fn collapsed(&mut self, it: &mut Expression<'a>, position: Option<Position>) {
        let Expression::CallExpression(call) = it else {
            return;
        };
        if self.chains.prints(call.span) {
            return;
        }
        let cx = self.cx;
        let kept = |value: &Expression<'a>| cx.loses_name(value);
        let Some(reals) = copies::collapse(call, cx.allocator(), &kept) else {
            return;
        };
        *it = self.joined(reals, position);
        self.changes += 1;
    }

    fn unwrapped(&mut self, it: &mut Expression<'a>, position: Option<Position>) {
        let Expression::SequenceExpression(sequence) = it else {
            return;
        };
        if sequence.expressions.len() != 1 || self.printed.prints(sequence.span) {
            return;
        }
        let only = sequence.expressions.pop().expect("one value");
        *it = self.pinned(self.cx.unnamed_value(only), position);
    }

    fn drops_declarators(&mut self, statement: &mut Statement<'a>) -> bool {
        let Statement::VariableDeclaration(declaration) = statement else {
            return false;
        };
        let before = declaration.declarations.len();
        let declarators = &self.declarators;
        declaration
            .declarations
            .retain(|declarator| !declarators.contains(&declarator.span()));
        self.changes += before - declaration.declarations.len();
        before > 0 && declaration.declarations.is_empty()
    }
}

impl<'a> VisitMut<'a> for Rewrite<'_, 'a, '_> {
    fn visit_statements(&mut self, it: &mut AVec<'a, Statement<'a>>) {
        let scoping = self.cx.scoping();
        let doomed = it.iter().any(|statement| {
            self.is_step(statement_step(statement, scoping))
                || matches!(statement, Statement::VariableDeclaration(declaration)
                    if declaration.declarations.iter().any(|d| self.declarators.contains(&d.span())))
        });
        if doomed {
            let taken = it.take_in(self.cx);
            for mut statement in taken {
                let step = self.is_step(statement_step(&statement, scoping));
                let emptied = self.drops_declarators(&mut statement);
                if step {
                    self.changes += 1;
                } else if !emptied {
                    it.push(statement);
                }
            }
        }
        walk_mut::walk_statements(self, it);
    }

    fn visit_sequence_expression(&mut self, it: &mut SequenceExpression<'a>) {
        let last = it.expressions.len().saturating_sub(1);
        let before = it.expressions.len();
        let dropped: Vec<bool> = it
            .expressions
            .iter()
            .enumerate()
            .map(|(index, expr)| index != last && self.drops_step(expr))
            .collect();
        let mut index = 0;
        it.expressions.retain(|_| {
            let keep = !dropped[index];
            index += 1;
            keep
        });
        self.changes += before - it.expressions.len();
        walk_mut::walk_sequence_expression(self, it);
    }

    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        let position = self.position.take();
        self.position = match &*it {
            Expression::ParenthesizedExpression(_) => position,
            other => operand_position(other),
        };
        walk_mut::walk_expression(self, it);
        self.position = None;
        self.unwrapped(it, position);
        if self.collapse {
            self.collapsed(it, position);
        }
    }
}
