use oxc_ast::ast::*;

#[derive(Clone, Copy)]
enum Step {
    Paren,
    First,
    Left,
    Test,
    Object,
    Right,
}

fn step(expression: &Expression<'_>) -> Option<Step> {
    match expression {
        Expression::ParenthesizedExpression(_) => Some(Step::Paren),
        Expression::ArrayExpression(array) => array
            .elements
            .first()
            .is_some_and(ArrayExpressionElement::is_expression)
            .then_some(Step::First),
        Expression::SequenceExpression(_) => Some(Step::First),
        Expression::BinaryExpression(_) | Expression::LogicalExpression(_) => Some(Step::Left),
        Expression::ConditionalExpression(_) => Some(Step::Test),
        Expression::AssignmentExpression(assign) => (assign.operator
            == oxc_syntax::operator::AssignmentOperator::Assign
            && matches!(assign.left, AssignmentTarget::AssignmentTargetIdentifier(_)))
        .then_some(Step::Right),
        Expression::StaticMemberExpression(member) => {
            (!is_value_read(member)).then_some(Step::Object)
        }
        _ => None,
    }
}

fn child<'k, 'a>(expression: &'k Expression<'a>, step: Step) -> Option<&'k Expression<'a>> {
    match (step, expression) {
        (Step::Paren, Expression::ParenthesizedExpression(it)) => Some(&it.expression),
        (Step::First, Expression::ArrayExpression(array)) => {
            array.elements.first()?.as_expression()
        }
        (Step::First, Expression::SequenceExpression(sequence)) => sequence.expressions.first(),
        (Step::Left, Expression::BinaryExpression(binary)) => Some(&binary.left),
        (Step::Left, Expression::LogicalExpression(logical)) => Some(&logical.left),
        (Step::Test, Expression::ConditionalExpression(conditional)) => Some(&conditional.test),
        (Step::Object, Expression::StaticMemberExpression(member)) => Some(&member.object),
        (Step::Right, Expression::AssignmentExpression(assign)) => Some(&assign.right),
        _ => None,
    }
}

fn child_mut<'k, 'a>(
    expression: &'k mut Expression<'a>,
    step: Step,
) -> Option<&'k mut Expression<'a>> {
    match (step, expression) {
        (Step::Paren, Expression::ParenthesizedExpression(it)) => Some(&mut it.expression),
        (Step::First, Expression::ArrayExpression(array)) => {
            array.elements.first_mut()?.as_expression_mut()
        }
        (Step::First, Expression::SequenceExpression(sequence)) => sequence.expressions.first_mut(),
        (Step::Left, Expression::BinaryExpression(binary)) => Some(&mut binary.left),
        (Step::Left, Expression::LogicalExpression(logical)) => Some(&mut logical.left),
        (Step::Test, Expression::ConditionalExpression(conditional)) => Some(&mut conditional.test),
        (Step::Object, Expression::StaticMemberExpression(member)) => Some(&mut member.object),
        (Step::Right, Expression::AssignmentExpression(assign)) => Some(&mut assign.right),
        _ => None,
    }
}

pub fn leading<'k, 'a>(expression: &'k Expression<'a>) -> &'k Expression<'a> {
    let mut at = expression;
    while let Some(inner) = step(at).and_then(|found| child(at, found)) {
        at = inner;
    }
    at
}

pub fn leading_mut<'k, 'a>(expression: &'k mut Expression<'a>) -> Option<&'k mut Expression<'a>> {
    match step(expression) {
        Some(found) => leading_mut(child_mut(expression, found)?),
        None => Some(expression),
    }
}

fn is_value_read(member: &StaticMemberExpression<'_>) -> bool {
    member.property.name.as_str() == "value"
        && matches!(
            member.object.without_parentheses(),
            Expression::CallExpression(_)
        )
}
