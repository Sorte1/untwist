use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::operator::{BinaryOperator, UnaryOperator};
use untwist_core::ast_util::global::is_global_reference;

const CONSTANT_GLOBALS: [&str; 3] = ["undefined", "NaN", "Infinity"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Value {
    Plain,
    Any,
}

fn leaf(expr: &Expression<'_>, scoping: &Scoping) -> Option<Value> {
    match expr {
        Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::StringLiteral(_) => Some(Value::Plain),
        Expression::TemplateLiteral(template) => {
            template.expressions.is_empty().then_some(Value::Plain)
        }
        Expression::BigIntLiteral(_) | Expression::RegExpLiteral(_) => Some(Value::Any),
        Expression::Identifier(id) => (CONSTANT_GLOBALS.contains(&id.name.as_str())
            && is_global_reference(scoping, id))
        .then_some(Value::Plain),
        _ => None,
    }
}

fn plain(expr: &Expression<'_>, scoping: &Scoping) -> bool {
    inert(expr, scoping) == Some(Value::Plain)
}

fn unary(expr: &UnaryExpression<'_>, scoping: &Scoping) -> Option<Value> {
    match expr.operator {
        UnaryOperator::Typeof | UnaryOperator::Void | UnaryOperator::LogicalNot => {
            inert(&expr.argument, scoping).map(|_| Value::Plain)
        }
        UnaryOperator::Delete => None,
        _ => plain(&expr.argument, scoping).then_some(Value::Plain),
    }
}

fn binary(expr: &BinaryExpression<'_>, scoping: &Scoping) -> Option<Value> {
    match expr.operator {
        BinaryOperator::In | BinaryOperator::Instanceof => None,
        BinaryOperator::StrictEquality | BinaryOperator::StrictInequality => {
            inert(&expr.left, scoping)?;
            inert(&expr.right, scoping).map(|_| Value::Plain)
        }
        _ => (plain(&expr.left, scoping) && plain(&expr.right, scoping)).then_some(Value::Plain),
    }
}

fn joined(values: &[Option<Value>]) -> Option<Value> {
    let mut joined = Value::Plain;
    for value in values {
        if (*value)? == Value::Any {
            joined = Value::Any;
        }
    }
    Some(joined)
}

fn inert(expr: &Expression<'_>, scoping: &Scoping) -> Option<Value> {
    match expr.without_parentheses() {
        Expression::UnaryExpression(expr) => unary(expr, scoping),
        Expression::BinaryExpression(expr) => binary(expr, scoping),
        Expression::LogicalExpression(expr) => {
            joined(&[inert(&expr.left, scoping), inert(&expr.right, scoping)])
        }
        Expression::ConditionalExpression(expr) => {
            inert(&expr.test, scoping)?;
            joined(&[
                inert(&expr.consequent, scoping),
                inert(&expr.alternate, scoping),
            ])
        }
        other => leaf(other, scoping),
    }
}

pub(crate) fn is_inert_tree(expr: &Expression<'_>, scoping: &Scoping) -> bool {
    inert(expr, scoping).is_some()
}
