use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_syntax::operator::LogicalOperator;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;

use crate::bindings::resolved_symbol;

const MAX_DEPTH: u32 = 16;

pub(crate) fn makers(
    program: &Program<'_>,
    scoping: &Scoping,
    is_regexp: &dyn Fn(SymbolId) -> bool,
    truth: &dyn Fn(&Expression<'_>) -> Option<bool>,
) -> FxHashSet<SymbolId> {
    let mut scan = Makers {
        scoping,
        is_regexp,
        truth,
        found: FxHashSet::default(),
    };
    scan.visit_program(program);
    scan.found
}

struct Makers<'s> {
    scoping: &'s Scoping,
    is_regexp: &'s dyn Fn(SymbolId) -> bool,
    truth: &'s dyn Fn(&Expression<'_>) -> Option<bool>,
    found: FxHashSet<SymbolId>,
}

fn simple_parameters(params: &FormalParameters<'_>) -> Option<Vec<SymbolId>> {
    if params.rest.is_some() {
        return None;
    }
    params
        .items
        .iter()
        .map(|param| match (&param.pattern, &param.initializer) {
            (BindingPattern::BindingIdentifier(id), None) => id.symbol_id.get(),
            _ => None,
        })
        .collect()
}

fn zero_index(member: &ComputedMemberExpression<'_>) -> bool {
    !member.optional
        && matches!(&member.expression, Expression::NumericLiteral(n) if n.value == 0.0)
}

impl Makers<'_> {
    fn truthy(&self, expr: &Expression<'_>) -> Option<bool> {
        match expr.without_parentheses() {
            Expression::ArrayExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_) => Some(true),
            other => (self.truth)(other),
        }
    }

    fn reduced<'k, 'a>(&self, expr: &'k Expression<'a>, depth: u32) -> &'k Expression<'a> {
        if depth > MAX_DEPTH {
            return expr;
        }
        let next = depth + 1;
        match expr.without_parentheses() {
            Expression::SequenceExpression(sequence) => sequence
                .expressions
                .last()
                .map_or(expr, |last| self.reduced(last, next)),
            Expression::LogicalExpression(logical) => self.reduced_logical(expr, logical, next),
            Expression::ConditionalExpression(conditional) => {
                match self.truthy(&conditional.test) {
                    Some(true) => self.reduced(&conditional.consequent, next),
                    Some(false) => self.reduced(&conditional.alternate, next),
                    None => expr,
                }
            }
            Expression::ComputedMemberExpression(member) if zero_index(member) => {
                match self.reduced(&member.object, next).without_parentheses() {
                    Expression::ArrayExpression(array) => match array.elements.as_slice() {
                        [element] => element
                            .as_expression()
                            .map_or(expr, |element| self.reduced(element, next)),
                        _ => expr,
                    },
                    _ => expr,
                }
            }
            other => other,
        }
    }

    fn reduced_logical<'k, 'a>(
        &self,
        expr: &'k Expression<'a>,
        logical: &'k LogicalExpression<'a>,
        next: u32,
    ) -> &'k Expression<'a> {
        let left = self.reduced(&logical.left, next);
        let takes_right = match (logical.operator, self.truthy(left)) {
            (LogicalOperator::Or, Some(left)) => !left,
            (LogicalOperator::And, Some(left)) => left,
            _ => return expr,
        };
        match takes_right {
            true => self.reduced(&logical.right, next),
            false => left,
        }
    }

    fn arrow<'k, 'a>(&self, expr: &'k Expression<'a>) -> Option<&'k ArrowFunctionExpression<'a>> {
        match self.reduced(expr, 0).without_parentheses() {
            Expression::ArrowFunctionExpression(arrow) => Some(arrow),
            _ => None,
        }
    }

    fn parameter(&self, argument: &Argument<'_>, params: &[SymbolId]) -> bool {
        let Some(argument) = argument.as_expression() else {
            return false;
        };
        matches!(self.reduced(argument, 0).without_parentheses(), Expression::Identifier(id)
            if resolved_symbol(id, self.scoping).is_some_and(|symbol| params.contains(&symbol)))
    }

    fn calls_regexp(&self, maker: &ArrowFunctionExpression<'_>) -> bool {
        let Some(params) = simple_parameters(&maker.params) else {
            return false;
        };
        let Some(Expression::CallExpression(inner)) = maker
            .get_expression()
            .map(|body| self.reduced(body, 0).without_parentheses())
        else {
            return false;
        };
        let callee = match self.reduced(&inner.callee, 0).without_parentheses() {
            Expression::Identifier(callee) => resolved_symbol(callee, self.scoping),
            _ => None,
        };
        !inner.optional
            && inner
                .arguments
                .iter()
                .all(|argument| self.parameter(argument, &params))
            && callee.is_some_and(|symbol| (self.is_regexp)(symbol))
    }

    fn forwards(&self, init: &Expression<'_>) -> bool {
        let Expression::CallExpression(outer) = self.reduced(init, 0).without_parentheses() else {
            return false;
        };
        let maker = self
            .arrow(&outer.callee)
            .and_then(ArrowFunctionExpression::get_expression)
            .and_then(|body| self.arrow(body));
        !outer.optional && maker.is_some_and(|maker| self.calls_regexp(maker))
    }
}

impl<'a> Visit<'a> for Makers<'_> {
    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        if it.kind == VariableDeclarationKind::Const {
            for declarator in &it.declarations {
                let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                    continue;
                };
                let maker = declarator
                    .init
                    .as_ref()
                    .is_some_and(|init| self.forwards(init));
                if let (true, Some(symbol)) = (maker, id.symbol_id.get()) {
                    self.found.insert(symbol);
                }
            }
        }
        walk::walk_variable_declaration(self, it);
    }
}
