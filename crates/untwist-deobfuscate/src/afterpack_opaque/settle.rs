use oxc_allocator::{GetAllocator, TakeIn};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_span::{GetSpan, Span};
use oxc_syntax::number::NumberBase;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::shorthand::walk_object_property_keeping_key;
use untwist_core::pass::Cx;
use untwist_eval::fold::{const_from_literal, const_to_expression, fold_binary, fold_unary, Const};

use super::predicate;
use crate::callable::truthy;

const NAN: &str = "NaN";
const INFINITY: &str = "Infinity";

pub(super) struct Settle<'c, 'a, 'x> {
    cx: &'c Cx<'a, 'x>,
    reads: FxHashMap<Span, Const>,
    callees: &'c FxHashSet<Span>,
    quoted: bool,
    operands: FxHashSet<Span>,
    touched: bool,
    picks: FxHashSet<Span>,
    called: FxHashSet<Span>,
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

fn reads_a_reference(operator: UnaryOperator) -> bool {
    matches!(operator, UnaryOperator::Typeof | UnaryOperator::Delete)
}

fn operand_spans(argument: &Expression<'_>) -> Vec<Span> {
    let mut spans = vec![argument.span()];
    let mut operand = argument;
    while let Expression::ParenthesizedExpression(inner) = operand {
        operand = &inner.expression;
        spans.push(operand.span());
    }
    spans
}

pub(super) fn value(expr: &Expression<'_>) -> Option<Const> {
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

fn index_of(key: &Expression<'_>) -> Option<usize> {
    match value(key)? {
        Const::Num(number) if number >= 0.0 && number.fract() == 0.0 => Some(number as usize),
        _ => None,
    }
}

fn truthiness(expr: &Expression<'_>) -> Option<bool> {
    if let Some(known) = value(expr) {
        return Some(truthy(&known));
    }
    match expr {
        Expression::ParenthesizedExpression(inner) => truthiness(&inner.expression),
        Expression::ArrayExpression(_) | Expression::ObjectExpression(_) => Some(true),
        Expression::LogicalExpression(logical) => {
            let left = truthiness(&logical.left)?;
            match (logical.operator, left) {
                (LogicalOperator::And, false) | (LogicalOperator::Or, true) => Some(left),
                (LogicalOperator::Coalesce, _) => None,
                _ => truthiness(&logical.right),
            }
        }
        _ => None,
    }
}

fn inert(expr: &Expression<'_>) -> bool {
    match expr {
        Expression::ParenthesizedExpression(inner) => inert(&inner.expression),
        Expression::ArrayExpression(array) => array
            .elements
            .iter()
            .all(|element| element.as_expression().is_some_and(is_literal)),
        Expression::LogicalExpression(logical) => {
            logical.operator != LogicalOperator::Coalesce
                && inert(&logical.left)
                && inert(&logical.right)
        }
        other => value(other).is_some(),
    }
}

fn picked_array<'k, 'a>(object: &'k mut Expression<'a>) -> Option<&'k mut ArrayExpression<'a>> {
    match object {
        Expression::ArrayExpression(array) => Some(array),
        Expression::ParenthesizedExpression(inner) => picked_array(&mut inner.expression),
        Expression::LogicalExpression(logical) => {
            let left = truthiness(&logical.left)?;
            match (logical.operator, left) {
                (LogicalOperator::Or, true) => picked_array(&mut logical.left),
                (LogicalOperator::Or, false) | (LogicalOperator::And, true)
                    if inert(&logical.left) =>
                {
                    picked_array(&mut logical.right)
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn is_reference(expr: &Expression<'_>) -> bool {
    matches!(
        expr.without_parentheses(),
        Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::PrivateFieldExpression(_)
            | Expression::ChainExpression(_)
            | Expression::Identifier(_)
    )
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
        quoted: bool,
    ) -> Self {
        Settle {
            cx,
            reads,
            callees,
            quoted,
            operands: FxHashSet::default(),
            touched: false,
            picks: FxHashSet::default(),
            called: FxHashSet::default(),
            replaced: 0,
            folded: 0,
        }
    }

    fn replace(&mut self, it: &mut Expression<'a>) -> bool {
        let span = it.span();
        let Some(value) = self.reads.remove(&span) else {
            return false;
        };
        let Some(literal) =
            const_to_expression(&value, span, self.cx).or_else(|| self.global_value(&value, span))
        else {
            return false;
        };
        if matches!(literal, Expression::Identifier(_)) && self.operands.contains(&span) {
            return false;
        }
        *it = literal;
        self.replaced += 1;
        true
    }

    fn free_name(&self, name: &str) -> bool {
        !self
            .cx
            .scoping()
            .symbol_names()
            .any(|declared| declared == name)
    }

    fn global_value(&self, value: &Const, span: Span) -> Option<Expression<'a>> {
        let name = match value {
            Const::Undefined => {
                let zero =
                    Expression::new_numeric_literal(span, 0.0, None, NumberBase::Decimal, self.cx);
                return Some(Expression::new_unary_expression(
                    span,
                    UnaryOperator::Void,
                    zero,
                    self.cx,
                ));
            }
            Const::Num(number) if number.is_nan() => NAN,
            Const::Num(number) if number.is_infinite() => INFINITY,
            _ => return None,
        };
        if !self.free_name(name) {
            return None;
        }
        let id = Expression::new_identifier(span, name, self.cx);
        let negative = matches!(value, Const::Num(number) if *number < 0.0);
        Some(match negative {
            true => {
                Expression::new_unary_expression(span, UnaryOperator::UnaryNegation, id, self.cx)
            }
            false => id,
        })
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

    fn pick_element(&mut self, it: &mut Expression<'a>) {
        let Expression::ComputedMemberExpression(member) = it else {
            return;
        };
        if !self.callees.contains(&member.span) && !self.quoted_pick(member.span) {
            return;
        }
        let Some(index) = index_of(&member.expression) else {
            return;
        };
        let Some(array) = picked_array(&mut member.object) else {
            return;
        };
        let literal_rest =
            array.elements.iter().enumerate().all(|(at, element)| {
                at == index || element.as_expression().is_some_and(is_literal)
            });
        let picked = array
            .elements
            .get_mut(index)
            .and_then(|e| e.as_expression_mut());
        let Some(picked) = picked.filter(|_| literal_rest) else {
            return;
        };
        *it = picked.take_in(self.cx);
        self.folded += 1;
    }

    fn quoted_pick(&self, span: Span) -> bool {
        let kept = self.called.contains(&span) || self.operands.contains(&span);
        self.quoted && self.picks.contains(&span) && !kept
    }

    fn note_pick(&mut self, it: &Expression<'a>) {
        if let Expression::ComputedMemberExpression(member) = it {
            if self.quoted && predicate::is_pick(member) {
                self.picks.insert(member.span);
            }
        }
    }

    fn pick(&mut self, it: &mut Expression<'a>) {
        self.pick_element(it);
        let Expression::LogicalExpression(logical) = it else {
            return;
        };
        let callee = self.callees.contains(&logical.span);
        if !callee && !self.quoted {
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
        let plain = match &logical.right {
            Expression::Identifier(id) => {
                id.name != "eval" && !self.operands.contains(&logical.span)
            }
            other => !callee && !is_reference(other),
        };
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
            self.note_pick(it);
            walk_mut::walk_expression(self, it);
            if self.touched {
                self.fold(it);
                self.pick(it);
            }
        }
        self.touched |= outer;
    }

    fn visit_unary_expression(&mut self, it: &mut UnaryExpression<'a>) {
        if reads_a_reference(it.operator) {
            self.operands.extend(operand_spans(&it.argument));
        }
        walk_mut::walk_unary_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &mut CallExpression<'a>) {
        self.called.insert(it.callee.without_parentheses().span());
        walk_mut::walk_call_expression(self, it);
    }

    fn visit_tagged_template_expression(&mut self, it: &mut TaggedTemplateExpression<'a>) {
        self.called.insert(it.tag.without_parentheses().span());
        walk_mut::walk_tagged_template_expression(self, it);
    }

    fn visit_object_property(&mut self, it: &mut ObjectProperty<'a>) {
        let allocator = self.cx.allocator();
        walk_object_property_keeping_key(self, it, allocator);
    }
}
