use oxc_allocator::{GetAllocator, TakeIn};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_span::{GetSpan, Span};
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::shorthand::walk_object_property_keeping_key;
use untwist_core::pass::Cx;
use untwist_eval::fold::{const_from_literal, const_to_expression, fold_binary, fold_unary, Const};

use crate::callable::truthy;

pub(super) struct Settle<'c, 'a, 'x> {
    cx: &'c Cx<'a, 'x>,
    reads: FxHashMap<Span, Const>,
    callees: &'c FxHashSet<Span>,
    touched: bool,
    pub(super) replaced: usize,
    pub(super) folded: usize,
}

fn is_numeric_unary(operator: UnaryOperator) -> bool {
    matches!(
        operator,
        UnaryOperator::UnaryPlus
            | UnaryOperator::UnaryNegation
            | UnaryOperator::BitwiseNot
            | UnaryOperator::LogicalNot
    )
}

fn value(expr: &Expression<'_>) -> Option<Const> {
    match expr {
        Expression::NumericLiteral(_) | Expression::BooleanLiteral(_) => const_from_literal(expr),
        Expression::UnaryExpression(unary) if is_numeric_unary(unary.operator) => {
            fold_unary(unary.operator, &value(&unary.argument)?)
        }
        Expression::BinaryExpression(binary)
            if !matches!(
                binary.operator,
                BinaryOperator::In | BinaryOperator::Instanceof
            ) =>
        {
            fold_binary(
                binary.operator,
                &value(&binary.left)?,
                &value(&binary.right)?,
            )
        }
        Expression::ParenthesizedExpression(inner) => value(&inner.expression),
        _ => None,
    }
}

fn is_literal(expr: &Expression<'_>) -> bool {
    matches!(
        expr,
        Expression::NumericLiteral(_) | Expression::BooleanLiteral(_)
    ) || matches!(expr, Expression::UnaryExpression(unary)
        if unary.operator == UnaryOperator::UnaryNegation
            && matches!(unary.argument, Expression::NumericLiteral(_)))
}

impl<'c, 'a, 'x> Settle<'c, 'a, 'x> {
    pub(super) fn new(
        cx: &'c Cx<'a, 'x>,
        reads: FxHashMap<Span, Const>,
        callees: &'c FxHashSet<Span>,
    ) -> Self {
        Settle {
            cx,
            reads,
            callees,
            touched: false,
            replaced: 0,
            folded: 0,
        }
    }

    fn replace(&mut self, it: &mut Expression<'a>) -> bool {
        let Expression::Identifier(id) = it else {
            return false;
        };
        let Some(value) = self.reads.remove(&id.span) else {
            return false;
        };
        let Some(literal) = const_to_expression(&value, id.span, self.cx) else {
            return false;
        };
        *it = literal;
        self.replaced += 1;
        true
    }

    fn fold(&mut self, it: &mut Expression<'a>) {
        if is_literal(it) {
            return;
        }
        let Some(literal) =
            value(it).and_then(|value| const_to_expression(&value, it.span(), self.cx))
        else {
            return;
        };
        *it = literal;
        self.folded += 1;
    }

    fn pick(&mut self, it: &mut Expression<'a>) {
        let Expression::LogicalExpression(logical) = it else {
            return;
        };
        if !self.callees.contains(&logical.span) {
            return;
        }
        let Some(left) = value(&logical.left) else {
            return;
        };
        let right_wins = match logical.operator {
            LogicalOperator::Or => !truthy(&left),
            LogicalOperator::And => truthy(&left),
            LogicalOperator::Coalesce => return,
        };
        let plain = matches!(&logical.right, Expression::Identifier(id) if id.name != "eval");
        if !right_wins || !plain {
            return;
        }
        *it = logical.right.take_in(self.cx);
        self.folded += 1;
    }
}

impl<'a> VisitMut<'a> for Settle<'_, 'a, '_> {
    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        let outer = std::mem::replace(&mut self.touched, false);
        if self.replace(it) {
            self.touched = true;
        } else {
            walk_mut::walk_expression(self, it);
            if self.touched {
                self.fold(it);
                self.pick(it);
            }
        }
        self.touched |= outer;
    }

    fn visit_object_property(&mut self, it: &mut ObjectProperty<'a>) {
        let allocator = self.cx.allocator();
        walk_object_property_keeping_key(self, it, allocator);
    }
}
