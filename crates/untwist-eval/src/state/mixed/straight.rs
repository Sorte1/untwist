use oxc_ast::ast::{Expression, Function, Statement};
use oxc_span::{GetSpan, Span};

fn note_expression(expr: &Expression<'_>, found: &mut Vec<Span>) {
    match expr.without_parentheses() {
        Expression::AssignmentExpression(node) => found.push(node.span),
        Expression::SequenceExpression(node) => {
            for item in &node.expressions {
                note_expression(item, found);
            }
        }
        _ => {}
    }
}

fn note_statement(statement: &Statement<'_>, found: &mut Vec<Span>) -> bool {
    match statement {
        Statement::ExpressionStatement(node) => note_expression(&node.expression, found),
        Statement::VariableDeclaration(_)
        | Statement::FunctionDeclaration(_)
        | Statement::EmptyStatement(_) => {}
        _ => return false,
    }
    true
}

fn in_consequent(statement: &Statement<'_>) -> Option<Vec<Span>> {
    let mut found = Vec::new();
    let straight = match statement {
        Statement::BlockStatement(block) => block
            .body
            .iter()
            .all(|statement| note_statement(statement, &mut found)),
        other => note_statement(other, &mut found),
    };
    straight.then_some(found)
}

fn in_gate(statement: &Statement<'_>, region: Span) -> Option<Vec<Span>> {
    match statement {
        Statement::IfStatement(node) if node.consequent.span() == region => {
            in_consequent(&node.consequent)
        }
        Statement::ExpressionStatement(node) => match node.expression.without_parentheses() {
            Expression::LogicalExpression(logical) if logical.right.span() == region => {
                let mut found = Vec::new();
                note_expression(&logical.right, &mut found);
                Some(found)
            }
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn assignments_in(function: &Function<'_>, region: Span) -> Option<Vec<Span>> {
    function
        .body
        .as_ref()?
        .statements
        .iter()
        .find_map(|statement| in_gate(statement, region))
}
