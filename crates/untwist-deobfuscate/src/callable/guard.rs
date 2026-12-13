use oxc_ast::ast::*;
use oxc_syntax::operator::LogicalOperator;
use oxc_syntax::symbol::SymbolId;
use untwist_eval::fold::Const;

use super::{index_of, truthy, Callee, MAX_DEPTH};
use crate::bindings::resolved_symbol;

impl Callee<'_> {
    pub(crate) fn typeof_function(&self, test: &Expression<'_>) -> Option<SymbolId> {
        let Expression::BinaryExpression(binary) = self.pure_pick(test, 0)?.without_parentheses()
        else {
            return None;
        };
        if !matches!(
            binary.operator,
            BinaryOperator::StrictEquality | BinaryOperator::Equality
        ) {
            return None;
        }
        self.typeof_operand(&binary.left, &binary.right)
            .or_else(|| self.typeof_operand(&binary.right, &binary.left))
    }

    fn typeof_operand(&self, operand: &Expression<'_>, text: &Expression<'_>) -> Option<SymbolId> {
        let Expression::UnaryExpression(unary) = operand.without_parentheses() else {
            return None;
        };
        let Expression::Identifier(id) = unary.argument.without_parentheses() else {
            return None;
        };
        let text = self.pure_pick(text, 0)?.without_parentheses();
        let plain = matches!(
            text,
            Expression::StringLiteral(_) | Expression::Identifier(_)
        );
        let names_function = plain && self.key_text(text) == Some("function");
        (unary.operator == UnaryOperator::Typeof && names_function)
            .then(|| resolved_symbol(id, self.scoping))
            .flatten()
    }

    pub(crate) fn picked_symbol(&self, expr: &Expression<'_>) -> Option<SymbolId> {
        match self.pure_pick(expr, 0)?.without_parentheses() {
            Expression::Identifier(id) => resolved_symbol(id, self.scoping),
            _ => None,
        }
    }

    pub(crate) fn pure_pick<'k, 'a>(
        &self,
        expr: &'k Expression<'a>,
        depth: u32,
    ) -> Option<&'k Expression<'a>> {
        if depth > MAX_DEPTH {
            return None;
        }
        let next = depth + 1;
        match expr.without_parentheses() {
            Expression::LogicalExpression(logical) => {
                let left = self.constant(&logical.left, next)?;
                let right = match logical.operator {
                    LogicalOperator::Or => !truthy(&left),
                    LogicalOperator::And => truthy(&left),
                    LogicalOperator::Coalesce => matches!(left, Const::Null | Const::Undefined),
                };
                right
                    .then(|| self.pure_pick(&logical.right, next))
                    .flatten()
            }
            Expression::ConditionalExpression(conditional) => {
                match truthy(&self.constant(&conditional.test, next)?) {
                    true => self.pure_pick(&conditional.consequent, next),
                    false => self.pure_pick(&conditional.alternate, next),
                }
            }
            Expression::ComputedMemberExpression(member) => {
                let Expression::ArrayExpression(array) =
                    self.pure_pick(&member.object, next)?.without_parentheses()
                else {
                    return Some(expr);
                };
                let index = index_of(&self.constant(&member.expression, next)?)?;
                let pure = array.elements.iter().all(|element| {
                    element
                        .as_expression()
                        .is_some_and(|element| self.pure(element, next))
                });
                let element = array.elements.get(index)?.as_expression()?;
                pure.then(|| self.pure_pick(element, next)).flatten()
            }
            _ => Some(expr),
        }
    }

    fn pure(&self, expr: &Expression<'_>, depth: u32) -> bool {
        match expr.without_parentheses() {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_) => true,
            Expression::Identifier(id) => resolved_symbol(id, self.scoping).is_some(),
            other => self.constant(other, depth).is_some(),
        }
    }
}
