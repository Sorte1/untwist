use oxc_ast::ast::*;
use oxc_span::Span;
use oxc_syntax::scope::ScopeFlags;

use crate::visit_js::{walk_js, VisitJs};

pub(super) fn is_returned_by(controller: &Expression<'_>, function: Span) -> bool {
    let mut returned = Returned {
        function,
        found: false,
    };
    match controller.without_parentheses() {
        Expression::CallExpression(call) => returned.enter(&call.callee),
        value => returned.found = returned.results_in(value),
    }
    returned.found
}

struct Returned {
    function: Span,
    found: bool,
}

impl Returned {
    fn enter<'a>(&mut self, callee: &Expression<'a>) {
        match callee.without_parentheses() {
            Expression::FunctionExpression(function) => {
                if let Some(body) = &function.body {
                    self.visit_function_body(body);
                }
            }
            Expression::ArrowFunctionExpression(arrow) => match &arrow.body {
                ArrowFunctionBody::FunctionBody(body) => self.visit_function_body(body),
                body => {
                    self.found = body
                        .as_expression()
                        .is_some_and(|value| self.results_in(value));
                }
            },
            _ => {}
        }
    }

    fn results_in(&self, value: &Expression<'_>) -> bool {
        match value.without_parentheses() {
            Expression::FunctionExpression(function) => function.span == self.function,
            Expression::ConditionalExpression(choice) => {
                self.results_in(&choice.consequent) || self.results_in(&choice.alternate)
            }
            Expression::SequenceExpression(sequence) => sequence
                .expressions
                .last()
                .is_some_and(|last| self.results_in(last)),
            _ => false,
        }
    }
}

impl<'a> VisitJs<'a> for Returned {
    crate::hooks!(
        visit_function,
        visit_arrow_function_expression,
        visit_return_statement
    );

    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_return_statement(&mut self, it: &ReturnStatement<'a>) {
        self.found |= it
            .argument
            .as_ref()
            .is_some_and(|value| self.results_in(value));
        walk_js::walk_return_statement(self, it);
    }
}
