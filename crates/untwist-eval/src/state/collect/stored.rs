use oxc_ast::ast::Expression;
use oxc_syntax::operator::UnaryOperator;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Stored {
    Function,
    EmptyObject,
    True,
    Other,
}

fn truth(expr: &Expression<'_>) -> Option<bool> {
    match expr.without_parentheses() {
        Expression::BooleanLiteral(literal) => Some(literal.value),
        Expression::NumericLiteral(literal) => Some(literal.value != 0.0),
        Expression::ArrayExpression(array) if array.elements.is_empty() => Some(true),
        other => negated(other),
    }
}

fn negated(expr: &Expression<'_>) -> Option<bool> {
    match expr.without_parentheses() {
        Expression::UnaryExpression(node) if node.operator == UnaryOperator::LogicalNot => {
            truth(&node.argument).map(|held| !held)
        }
        _ => None,
    }
}

fn is_true(expr: &Expression<'_>) -> bool {
    match expr.without_parentheses() {
        Expression::BooleanLiteral(literal) => literal.value,
        other => negated(other) == Some(true),
    }
}

impl Stored {
    pub(super) fn of(value: &Expression<'_>) -> Self {
        match value.without_parentheses() {
            Expression::ObjectExpression(object) if object.properties.is_empty() => {
                Self::EmptyObject
            }
            other if is_true(other) => Self::True,
            _ => Self::Other,
        }
    }
}
