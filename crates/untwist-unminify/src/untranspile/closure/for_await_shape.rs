use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::operator::{AssignmentOperator, LogicalOperator, UnaryOperator};
use oxc_syntax::symbol::SymbolId;

use super::chain::callee_path;

pub const MAKE: &str = "makeAsyncIterator";

pub struct Names {
    pub step: String,
    pub iterator: String,
    pub closer: String,
    pub error: String,
    pub caught: Option<String>,
    pub value: String,
}

pub struct Found<'k, 'a> {
    pub names: Names,
    pub label: &'k str,
    pub inner: Option<&'k str>,
    pub body: &'k [Statement<'a>],
}

pub fn ident_name<'k>(expression: &'k Expression<'_>) -> Option<&'k str> {
    match expression.without_parentheses() {
        Expression::Identifier(id) => Some(id.name.as_str()),
        _ => None,
    }
}

fn target_name<'k>(target: &'k AssignmentTarget<'_>) -> Option<&'k str> {
    match target {
        AssignmentTarget::AssignmentTargetIdentifier(id) => Some(id.name.as_str()),
        _ => None,
    }
}

fn assignment<'k, 'a>(statement: &'k Statement<'a>) -> Option<(&'k str, &'k Expression<'a>)> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = statement.expression.without_parentheses()
    else {
        return None;
    };
    (assign.operator == AssignmentOperator::Assign)
        .then(|| Some((target_name(&assign.left)?, &assign.right)))
        .flatten()
}

fn member_of<'k>(expression: &'k Expression<'_>, property: &str) -> Option<&'k str> {
    match expression.without_parentheses() {
        Expression::StaticMemberExpression(member)
            if !member.optional && member.property.name.as_str() == property =>
        {
            ident_name(&member.object)
        }
        _ => None,
    }
}

fn is_undefined(expression: &Expression<'_>) -> bool {
    match expression.without_parentheses() {
        Expression::UnaryExpression(unary) => {
            unary.operator == UnaryOperator::Void
                && matches!(&unary.argument, Expression::NumericLiteral(zero) if zero.value == 0.0)
        }
        Expression::Identifier(id) => id.name.as_str() == "undefined",
        _ => false,
    }
}

fn only<'k, 'a>(statement: &'k Statement<'a>) -> &'k Statement<'a> {
    match statement {
        Statement::BlockStatement(block) if block.body.len() == 1 => &block.body[0],
        other => other,
    }
}

fn breaks_to(statement: &Statement<'_>, label: &str) -> bool {
    matches!(only(statement), Statement::BreakStatement(jump)
        if jump.label.as_ref().is_some_and(|found| found.name.as_str() == label))
}

fn awaited<'k, 'a>(expression: &'k Expression<'a>) -> Option<&'k CallExpression<'a>> {
    let Expression::AwaitExpression(wait) = expression.without_parentheses() else {
        return None;
    };
    match wait.argument.without_parentheses() {
        Expression::CallExpression(call) if !call.optional => Some(call),
        _ => None,
    }
}

fn step_test(statement: &Statement<'_>, step: &str, label: &str) -> bool {
    let Statement::IfStatement(test) = statement else {
        return false;
    };
    test.alternate.is_none()
        && member_of(&test.test, "done") == Some(step)
        && breaks_to(&test.consequent, label)
}

struct Head<'k, 'a> {
    iterator: &'k str,
    inner: Option<&'k str>,
    body: &'k [Statement<'a>],
}

fn made<'k, 'a>(
    statement: &'k Statement<'a>,
    root: SymbolId,
    scoping: &Scoping,
) -> Option<(&'k str, &'k Expression<'a>)> {
    let (iterator, call) = assignment(statement)?;
    let Expression::CallExpression(call) = call.without_parentheses() else {
        return None;
    };
    let [source] = call.arguments.as_slice() else {
        return None;
    };
    let made_ok =
        !call.optional && callee_path(&call.callee, root, scoping).is_some_and(|path| path == MAKE);
    made_ok
        .then(|| Some((iterator, source.as_expression()?)))
        .flatten()
}

fn head<'k, 'a>(
    block: &'k [Statement<'a>],
    root: SymbolId,
    scoping: &Scoping,
) -> Option<Head<'k, 'a>> {
    let [first, looped] = block else {
        return None;
    };
    let (iterator, _) = made(first, root, scoping)?;
    let (inner, looped) = match looped {
        Statement::LabeledStatement(labeled) => (Some(labeled.label.name.as_str()), &labeled.body),
        other => (None, other),
    };
    let Statement::WhileStatement(endless) = looped else {
        return None;
    };
    let endless_ok = matches!(endless.test.without_parentheses(),
        Expression::BooleanLiteral(yes) if yes.value);
    let Statement::BlockStatement(body) = &endless.body else {
        return None;
    };
    endless_ok.then_some(Head {
        iterator,
        inner,
        body: &body.body,
    })
}

fn steps<'k>(body: &'k [Statement<'_>], iterator: &str, label: &str) -> Option<(&'k str, &'k str)> {
    let [cleared, stepped, test, valued, ..] = body else {
        return None;
    };
    let (step, value) = assignment(cleared)?;
    let (again, next) = assignment(stepped)?;
    let call = awaited(next)?;
    let next_ok = call.arguments.is_empty() && member_of(&call.callee, "next") == Some(iterator);
    let (bound, read) = assignment(valued)?;
    let value_ok = member_of(read, "value") == Some(step);
    (is_undefined(value) && again == step && next_ok && step_test(test, step, label) && value_ok)
        .then_some((step, bound))
}

fn caught<'k>(handler: &'k CatchClause<'_>) -> Option<(&'k str, Option<&'k str>)> {
    let Some(BindingPattern::BindingIdentifier(param)) =
        handler.param.as_ref().map(|param| &param.pattern)
    else {
        return None;
    };
    let param = param.name.as_str();
    let error_of = |statement: &'k Statement<'_>, from: &str| -> Option<&'k str> {
        let (error, record) = assignment(statement)?;
        let Expression::ObjectExpression(record) = record.without_parentheses() else {
            return None;
        };
        let [ObjectPropertyKind::ObjectProperty(property)] = record.properties.as_slice() else {
            return None;
        };
        let keyed = !property.computed
            && !property.method
            && property
                .key
                .static_name()
                .is_some_and(|key| key.as_str() == Some("error"));
        (keyed && ident_name(&property.value) == Some(from)).then_some(error)
    };
    match handler.body.body.as_slice() {
        [record] => Some((error_of(record, param)?, None)),
        [copied, record] => {
            let (kept, from) = assignment(copied)?;
            (ident_name(from) == Some(param)).then_some(())?;
            Some((error_of(record, kept)?, Some(kept)))
        }
        _ => None,
    }
}

fn negated<'k>(expression: &'k Expression<'_>) -> Option<&'k Expression<'k>> {
    match expression.without_parentheses() {
        Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::LogicalNot => {
            Some(&unary.argument)
        }
        _ => None,
    }
}

fn close_test<'k>(test: &'k Expression<'_>, step: &str, iterator: &str) -> Option<&'k str> {
    let Expression::LogicalExpression(outer) = test.without_parentheses() else {
        return None;
    };
    let Expression::LogicalExpression(left) = outer.left.without_parentheses() else {
        return None;
    };
    let ors = outer.operator == LogicalOperator::Or && left.operator == LogicalOperator::Or;
    let first = negated(&left.left).and_then(ident_name) == Some(step);
    let done = member_of(&left.right, "done") == Some(step);
    let Expression::AssignmentExpression(fetch) = negated(&outer.right)?.without_parentheses()
    else {
        return None;
    };
    let fetched = fetch.operator == AssignmentOperator::Assign
        && member_of(&fetch.right, "return") == Some(iterator);
    (ors && first && done && fetched)
        .then(|| target_name(&fetch.left))
        .flatten()
}

fn rethrows(statement: &Statement<'_>, error: &str) -> bool {
    let Statement::IfStatement(test) = statement else {
        return false;
    };
    test.alternate.is_none()
        && ident_name(&test.test) == Some(error)
        && matches!(only(&test.consequent), Statement::ThrowStatement(thrown)
            if member_of(&thrown.argument, "error") == Some(error))
}

fn closes(finalizer: &[Statement<'_>], step: &str, iterator: &str, error: &str) -> Option<String> {
    let [Statement::LabeledStatement(labeled)] = finalizer else {
        return None;
    };
    let Statement::TryStatement(attempt) = &labeled.body else {
        return None;
    };
    let [Statement::IfStatement(test), called] = attempt.block.body.as_slice() else {
        return None;
    };
    let label = labeled.label.name.as_str();
    let closer = close_test(&test.test, step, iterator)?;
    let Statement::ExpressionStatement(called) = called else {
        return None;
    };
    let call = awaited(&called.expression)?;
    let call_ok = member_of(&call.callee, "call") == Some(closer)
        && matches!(call.arguments.as_slice(), [Argument::Identifier(id)] if id.name.as_str() == iterator);
    let inner = attempt.finalizer.as_ref()?;
    let rethrown = matches!(inner.body.as_slice(), [only] if rethrows(only, error));
    (test.alternate.is_none()
        && breaks_to(&test.consequent, label)
        && attempt.handler.is_none()
        && call_ok
        && rethrown)
        .then(|| closer.to_string())
}

pub fn found<'k, 'a>(
    statement: &'k Statement<'a>,
    root: SymbolId,
    scoping: &Scoping,
) -> Option<Found<'k, 'a>> {
    let Statement::LabeledStatement(labeled) = statement else {
        return None;
    };
    let Statement::TryStatement(attempt) = &labeled.body else {
        return None;
    };
    let label = labeled.label.name.as_str();
    let head = head(&attempt.block.body, root, scoping)?;
    let (step, value) = steps(head.body, head.iterator, label)?;
    let (error, kept) = caught(attempt.handler.as_ref()?)?;
    let closer = closes(
        &attempt.finalizer.as_ref()?.body,
        step,
        head.iterator,
        error,
    )?;
    Some(Found {
        names: Names {
            step: step.to_string(),
            iterator: head.iterator.to_string(),
            closer,
            error: error.to_string(),
            caught: kept.map(str::to_string),
            value: value.to_string(),
        },
        label,
        inner: head.inner,
        body: head.body.get(4..)?,
    })
}
