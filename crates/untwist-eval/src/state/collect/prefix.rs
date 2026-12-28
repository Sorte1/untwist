use oxc_ast::ast::{Expression, LogicalOperator, Statement};
use oxc_span::{GetSpan, Span};

use super::gate_guard;

fn gate_test(statement: &Statement<'_>, undefined_is_global: bool) -> Option<Span> {
    match statement {
        Statement::IfStatement(node) if node.alternate.is_none() => {
            gate_guard(&node.test, undefined_is_global).map(|_| node.test.span())
        }
        Statement::ExpressionStatement(node) => match node.expression.without_parentheses() {
            Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::And => {
                gate_guard(&logical.left, undefined_is_global).map(|_| logical.left.span())
            }
            _ => None,
        },
        _ => None,
    }
}

fn keeps_prefix(statement: &Statement<'_>) -> bool {
    matches!(
        statement,
        Statement::VariableDeclaration(_)
            | Statement::ExpressionStatement(_)
            | Statement::FunctionDeclaration(_)
            | Statement::EmptyStatement(_)
    )
}

pub(super) fn prefix_gate_tests(
    statements: &[Statement<'_>],
    undefined_is_global: bool,
    out: &mut Vec<Span>,
) {
    for statement in statements {
        if let Some(test) = gate_test(statement, undefined_is_global) {
            out.push(test);
        } else if !keeps_prefix(statement) {
            return;
        }
    }
}
