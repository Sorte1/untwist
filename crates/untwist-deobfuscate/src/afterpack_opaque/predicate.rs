use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_span::Span;

use crate::hooked::Hooks;

const MAX_DEPTH: u32 = 32;

fn is_zero(expr: &Expression<'_>) -> bool {
    matches!(expr.without_parentheses(), Expression::NumericLiteral(n) if n.value == 0.0)
}

fn arithmetic<'k>(expr: &'k Expression<'_>, name: &mut Option<&'k str>, depth: u32) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    match expr.without_parentheses() {
        Expression::NumericLiteral(_) => true,
        Expression::Identifier(id) => *name.get_or_insert(id.name.as_str()) == id.name.as_str(),
        Expression::UnaryExpression(unary) => {
            matches!(
                unary.operator,
                UnaryOperator::BitwiseNot | UnaryOperator::UnaryNegation | UnaryOperator::UnaryPlus
            ) && arithmetic(&unary.argument, name, depth + 1)
        }
        Expression::BinaryExpression(binary) => {
            (binary.operator.is_arithmetic() || binary.operator.is_bitwise())
                && arithmetic(&binary.left, name, depth + 1)
                && arithmetic(&binary.right, name, depth + 1)
        }
        _ => false,
    }
}

fn predicate_test(expr: &Expression<'_>) -> bool {
    let Expression::BinaryExpression(binary) = expr.without_parentheses() else {
        return false;
    };
    let mut name = None;
    matches!(
        binary.operator,
        BinaryOperator::StrictEquality | BinaryOperator::StrictInequality
    ) && is_zero(&binary.right)
        && arithmetic(&binary.left, &mut name, 0)
        && name.is_some()
}

fn single(expr: &Expression<'_>) -> bool {
    matches!(expr.without_parentheses(), Expression::ArrayExpression(array)
        if array.elements.len() == 1 && array.elements[0].as_expression().is_some())
}

pub(super) fn is_pick(member: &ComputedMemberExpression<'_>) -> bool {
    let Expression::LogicalExpression(choice) = member.object.without_parentheses() else {
        return false;
    };
    let Expression::LogicalExpression(guarded) = choice.left.without_parentheses() else {
        return false;
    };
    !member.optional
        && is_zero(&member.expression)
        && choice.operator == LogicalOperator::Or
        && guarded.operator == LogicalOperator::And
        && predicate_test(&guarded.left)
        && single(&guarded.right)
        && single(&choice.right)
}

pub(super) fn reads(program: &Program<'_>) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut expression = |it: &Expression<'_>| {
        let Expression::ComputedMemberExpression(member) = it else {
            return;
        };
        if !is_pick(member) {
            return;
        }
        let mut reference = |id: &IdentifierReference<'_>| spans.push(id.span);
        Hooks {
            reference: Some(&mut reference),
            ..Hooks::default()
        }
        .visit_expression(&member.object);
    };
    Hooks {
        expression: Some(&mut expression),
        ..Hooks::default()
    }
    .visit_program(program);
    spans
}
