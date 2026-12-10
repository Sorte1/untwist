use oxc_allocator::{TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::VisitMut;
use oxc_span::{GetSpan, Span};
use rustc_hash::FxHashMap;
use untwist_core::pass::Cx;

use super::machine::{assignment, Machine};
use crate::hooked::HooksMut;

pub(super) struct Rewrite<'c, 'a, 'x> {
    cx: &'c Cx<'a, 'x>,
    orders: FxHashMap<Span, Vec<usize>>,
    changes: usize,
}

fn stripped(mut expr: Expression<'_>) -> Expression<'_> {
    while let Expression::ParenthesizedExpression(paren) = expr {
        expr = paren.unbox().expression;
    }
    expr
}

fn branches(mut value: Expression<'_>) -> Vec<Expression<'_>> {
    let mut out = Vec::new();
    loop {
        match stripped(value) {
            Expression::ConditionalExpression(conditional) => {
                let conditional = conditional.unbox();
                out.push(conditional.consequent);
                value = conditional.alternate;
            }
            other => {
                out.push(other);
                return out;
            }
        }
    }
}

fn effects(branch: Expression<'_>) -> Vec<Expression<'_>> {
    let Expression::SequenceExpression(sequence) = stripped(branch) else {
        return Vec::new();
    };
    let mut expressions: Vec<_> = sequence.unbox().expressions.into_iter().collect();
    expressions.pop();
    expressions
}

fn assignment_mut<'k, 'a>(body: &'k mut Statement<'a>) -> Option<&'k mut AssignmentExpression<'a>> {
    let statement = match body {
        Statement::BlockStatement(block) => block.body.first_mut()?,
        other => other,
    };
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    match statement.expression.without_parentheses_mut() {
        Expression::AssignmentExpression(assignment) => Some(assignment),
        _ => None,
    }
}

impl<'c, 'a, 'x> Rewrite<'c, 'a, 'x> {
    pub(super) fn new(cx: &'c Cx<'a, 'x>, machines: Vec<Machine>) -> Self {
        let orders = machines
            .into_iter()
            .map(|machine| (machine.looped, machine.order))
            .collect();
        Rewrite {
            cx,
            orders,
            changes: 0,
        }
    }

    fn planned_loop(&self, looped: &WhileStatement<'a>) -> bool {
        self.orders.contains_key(&looped.span) && assignment(&looped.body).is_some()
    }

    fn planned(&self, statement: &Statement<'a>) -> bool {
        matches!(statement, Statement::WhileStatement(looped) if self.planned_loop(looped))
    }

    fn unrolled(&mut self, mut looped: WhileStatement<'a>, out: &mut AVec<'a, Statement<'a>>) {
        let order = self.orders.remove(&looped.span).unwrap_or_default();
        let Some(assignment) = assignment_mut(&mut looped.body) else {
            out.push(Statement::new_while_statement(
                looped.span,
                looped.test,
                looped.body,
                self.cx,
            ));
            return;
        };
        let value = assignment.right.take_in(self.cx);
        let mut branches: Vec<Option<Expression<'a>>> =
            branches(value).into_iter().map(Some).collect();
        for index in order {
            let Some(branch) = branches.get_mut(index).and_then(Option::take) else {
                continue;
            };
            for effect in effects(branch) {
                out.push(Statement::new_expression_statement(
                    effect.span(),
                    effect,
                    self.cx,
                ));
            }
        }
        self.changes += 1;
    }
}

impl<'a> Rewrite<'_, 'a, '_> {
    fn statements(&mut self, it: &mut AVec<'a, Statement<'a>>) {
        if !it.iter().any(|statement| self.planned(statement)) {
            return;
        }
        let taken = it.take_in(self.cx);
        for statement in taken {
            match statement {
                Statement::WhileStatement(looped) if self.planned_loop(&looped) => {
                    self.unrolled(looped.unbox(), it);
                }
                other => it.push(other),
            }
        }
    }

    pub(super) fn run(mut self, program: &mut Program<'a>) -> usize {
        let mut statements = |it: &mut AVec<'a, Statement<'a>>| self.statements(it);
        HooksMut {
            statements: Some(&mut statements),
            ..HooksMut::default()
        }
        .visit_program(program);
        self.changes
    }
}
