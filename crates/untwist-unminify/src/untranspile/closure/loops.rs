use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::{AssignmentOperator, UnaryOperator};
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;

use super::chain::resolves_to;
use super::iterate::{unsequenced, Roles};
use super::walk::Walk;

#[derive(Debug)]
pub struct Plan {
    pub declarations: Vec<Span>,
    pub declared: bool,
    pub values: Vec<Span>,
    pub removed: Vec<Span>,
}

fn call_callee<'k, 'a>(expression: Option<&'k Expression<'a>>) -> Option<Span> {
    let Some(Expression::CallExpression(call)) = expression.map(Expression::without_parentheses)
    else {
        return None;
    };
    unsequenced(&call.callee).map(GetSpan::span)
}

fn removed_callees(
    statements: &[Statement<'_>],
    at: usize,
    attempt: &TryStatement<'_>,
) -> Vec<Span> {
    let made = match &statements[at] {
        Statement::ExpressionStatement(statement) => match &statement.expression {
            Expression::AssignmentExpression(assign) => call_callee(Some(&assign.right)),
            _ => None,
        },
        other => var_declarators(other)
            .and_then(|declarators| declarators.first())
            .and_then(|declarator| call_callee(declarator.init.as_ref())),
    };
    let closed = attempt
        .finalizer
        .as_ref()
        .and_then(|finalizer| match finalizer.body.first() {
            Some(Statement::ExpressionStatement(statement)) => {
                call_callee(Some(&statement.expression))
            }
            _ => None,
        });
    made.into_iter().chain(closed).collect()
}

fn declared_symbol(declarator: &VariableDeclarator<'_>) -> Option<SymbolId> {
    match &declarator.id {
        BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
        _ => None,
    }
}

fn is_symbol(expression: &Expression<'_>, symbol: SymbolId, scoping: &Scoping) -> bool {
    matches!(expression.without_parentheses(),
        Expression::Identifier(id) if resolves_to(id, symbol, scoping))
}

pub fn is_member(
    expression: &Expression<'_>,
    symbol: SymbolId,
    name: &str,
    scoping: &Scoping,
) -> bool {
    matches!(expression.without_parentheses(),
        Expression::StaticMemberExpression(member)
            if !member.optional && member.property.name.as_str() == name
                && is_symbol(&member.object, symbol, scoping))
}

fn is_next(expression: &Expression<'_>, iterator: SymbolId, scoping: &Scoping) -> bool {
    matches!(expression.without_parentheses(),
        Expression::CallExpression(call)
            if !call.optional && call.arguments.is_empty()
                && is_member(&call.callee, iterator, "next", scoping))
}

struct Heads<'k, 'a> {
    reassigned: bool,
    iterator: SymbolId,
    key: SymbolId,
    declarations: Vec<Span>,
    attempt: &'k TryStatement<'a>,
}

fn var_declarators<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k [VariableDeclarator<'a>]> {
    match statement {
        Statement::VariableDeclaration(declaration)
            if declaration.kind == VariableDeclarationKind::Var =>
        {
            Some(declaration.declarations.as_slice())
        }
        _ => None,
    }
}

fn value_declarators<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k [VariableDeclarator<'a>]> {
    match statement {
        Statement::VariableDeclaration(declaration)
            if matches!(
                declaration.kind,
                VariableDeclarationKind::Var | VariableDeclarationKind::Let
            ) =>
        {
            Some(declaration.declarations.as_slice())
        }
        _ => None,
    }
}

fn iterator_of(
    declarator: &VariableDeclarator<'_>,
    roles: &Roles<'_>,
    scoping: &Scoping,
) -> Option<SymbolId> {
    let Some(Expression::CallExpression(call)) = declarator
        .init
        .as_ref()
        .map(Expression::without_parentheses)
    else {
        return None;
    };
    let one =
        call.arguments.len() == 1 && call.arguments.first().is_some_and(Argument::is_expression);
    (one && !call.optional && roles.calls(&call.callee, roles.make, scoping))
        .then(|| declared_symbol(declarator))
        .flatten()
}

fn key_of(
    declarator: &VariableDeclarator<'_>,
    iterator: SymbolId,
    scoping: &Scoping,
) -> Option<SymbolId> {
    let init = declarator.init.as_ref()?;
    is_next(init, iterator, scoping)
        .then(|| declared_symbol(declarator))
        .flatten()
}

fn is_make(call: &Expression<'_>, roles: &Roles<'_>, scoping: &Scoping) -> bool {
    let Expression::CallExpression(call) = call.without_parentheses() else {
        return false;
    };
    let one =
        call.arguments.len() == 1 && call.arguments.first().is_some_and(Argument::is_expression);
    one && !call.optional && roles.calls(&call.callee, roles.make, scoping)
}

fn reassigned_iterator(
    statement: &Statement<'_>,
    roles: &Roles<'_>,
    scoping: &Scoping,
) -> Option<SymbolId> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = &statement.expression else {
        return None;
    };
    let AssignmentTarget::AssignmentTargetIdentifier(id) = &assign.left else {
        return None;
    };
    let symbol = id
        .reference_id
        .get()
        .and_then(|reference| scoping.get_reference(reference).symbol_id())?;
    let Expression::CallExpression(call) = assign.right.without_parentheses() else {
        return None;
    };
    let same = matches!(call.arguments.first().and_then(Argument::as_expression),
        Some(argument) if is_symbol(argument, symbol, scoping));
    (assign.operator == AssignmentOperator::Assign
        && same
        && is_make(&assign.right, roles, scoping))
    .then_some(symbol)
}

fn reassigned_heads(
    statements: &[Statement<'_>],
    at: usize,
    roles: &Roles<'_>,
    scoping: &Scoping,
) -> Option<(SymbolId, SymbolId, usize)> {
    let iterator = reassigned_iterator(statements.get(at)?, roles, scoping)?;
    let [stepped] = var_declarators(statements.get(at + 1)?)? else {
        return None;
    };
    Some((iterator, key_of(stepped, iterator, scoping)?, at + 2))
}

fn declared_heads(
    statements: &[Statement<'_>],
    at: usize,
    roles: &Roles<'_>,
    scoping: &Scoping,
) -> Option<(SymbolId, SymbolId, usize)> {
    let declarators = var_declarators(statements.get(at)?)?;
    match declarators {
        [made, stepped] => {
            let iterator = iterator_of(made, roles, scoping)?;
            Some((iterator, key_of(stepped, iterator, scoping)?, at + 1))
        }
        [made] => {
            let iterator = iterator_of(made, roles, scoping)?;
            let [stepped] = var_declarators(statements.get(at + 1)?)? else {
                return None;
            };
            Some((iterator, key_of(stepped, iterator, scoping)?, at + 2))
        }
        _ => None,
    }
}

fn heads<'k, 'a>(
    statements: &'k [Statement<'a>],
    at: usize,
    roles: &Roles<'_>,
    scoping: &Scoping,
) -> Option<Heads<'k, 'a>> {
    let declared = declared_heads(statements, at, roles, scoping);
    let reassigned = declared.is_none();
    let (iterator, key, next) =
        declared.or_else(|| reassigned_heads(statements, at, roles, scoping))?;
    let Statement::TryStatement(attempt) = statements.get(next)? else {
        return None;
    };
    let declarations = statements[at..next].iter().map(GetSpan::span).collect();
    Some(Heads {
        reassigned,
        iterator,
        key,
        declarations,
        attempt,
    })
}

fn closes(
    attempt: &TryStatement<'_>,
    heads: &Heads<'_, '_>,
    roles: &Roles<'_>,
    scoping: &Scoping,
) -> bool {
    let Some(finalizer) = attempt.finalizer.as_ref() else {
        return false;
    };
    let [Statement::ExpressionStatement(statement)] = finalizer.body.as_slice() else {
        return false;
    };
    let Expression::CallExpression(call) = statement.expression.without_parentheses() else {
        return false;
    };
    let arguments: Vec<&Expression<'_>> = call
        .arguments
        .iter()
        .filter_map(Argument::as_expression)
        .collect();
    attempt.handler.is_none()
        && !call.optional
        && roles.calls(&call.callee, roles.close, scoping)
        && matches!(arguments.as_slice(), [iterator, key]
            if is_symbol(iterator, heads.iterator, scoping) && is_symbol(key, heads.key, scoping))
}

fn looped<'k, 'a>(attempt: &'k TryStatement<'a>) -> Option<&'k ForStatement<'a>> {
    let [only] = attempt.block.body.as_slice() else {
        return None;
    };
    let statement = match only {
        Statement::LabeledStatement(labeled) => &labeled.body,
        other => other,
    };
    match statement {
        Statement::ForStatement(for_loop) => Some(for_loop),
        _ => None,
    }
}

fn steps(for_loop: &ForStatement<'_>, heads: &Heads<'_, '_>, scoping: &Scoping) -> bool {
    let test = matches!(for_loop.test.as_ref().map(Expression::without_parentheses),
        Some(Expression::UnaryExpression(unary))
            if unary.operator == UnaryOperator::LogicalNot
                && is_member(&unary.argument, heads.key, "done", scoping));
    let update = matches!(for_loop.update.as_ref().map(Expression::without_parentheses),
        Some(Expression::AssignmentExpression(assign))
            if assign.operator == AssignmentOperator::Assign
                && matches!(&assign.left, AssignmentTarget::AssignmentTargetIdentifier(id)
                    if resolves_to(id, heads.key, scoping))
                && is_next(&assign.right, heads.iterator, scoping));
    for_loop.init.is_none() && test && update
}

fn declares_value(body: &Statement<'_>, key: SymbolId, scoping: &Scoping) -> bool {
    let Statement::BlockStatement(block) = body else {
        return false;
    };
    let Some(declarators) = block.body.first().and_then(value_declarators) else {
        return false;
    };
    declarators.first().is_some_and(|first| {
        matches!(first.id, BindingPattern::BindingIdentifier(_))
            && first
                .init
                .as_ref()
                .is_some_and(|init| is_member(init, key, "value", scoping))
    })
}

fn references(symbol: SymbolId, scoping: &Scoping) -> usize {
    scoping.get_resolved_reference_ids(symbol).len()
}

fn function_scope(scope: ScopeId, scoping: &Scoping) -> Option<ScopeId> {
    scoping.scope_ancestors(scope).find(|ancestor| {
        let flags = scoping.scope_flags(*ancestor);
        flags.is_function() && !flags.is_arrow()
    })
}

fn reads_own_arguments(symbol: SymbolId, scoping: &Scoping) -> bool {
    let home = scoping.symbol_scope_id(symbol);
    scoping
        .root_unresolved_references()
        .iter()
        .filter(|(name, _)| name.as_str() == "arguments")
        .flat_map(|(_, ids)| ids.iter())
        .any(|id| function_scope(scoping.get_reference(*id).scope_id(), scoping) == Some(home))
}

pub fn plan_at(
    statements: &[Statement<'_>],
    at: usize,
    roles: &Roles<'_>,
    scoping: &Scoping,
) -> Option<Plan> {
    let heads = heads(statements, at, roles, scoping)?;
    if heads.reassigned && reads_own_arguments(heads.iterator, scoping) {
        return None;
    }
    let for_loop = looped(heads.attempt)?;
    if !closes(heads.attempt, &heads, roles, scoping) || !steps(for_loop, &heads, scoping) {
        return None;
    }
    if !matches!(for_loop.body, Statement::BlockStatement(_)) {
        return None;
    }
    let mut reads = Walk::values(heads.key, scoping);
    reads.visit_statement(&for_loop.body);
    let accounted_key = 3 + reads.values.len() + reads.other;
    let clean = reads.other == 0
        && references(heads.iterator, scoping) == if heads.reassigned { 5 } else { 3 }
        && references(heads.key, scoping) == accounted_key;
    if !clean {
        return None;
    }
    let declared = declares_value(&for_loop.body, heads.key, scoping);
    if declared && reads.values.len() != 1 {
        return None;
    }
    if !declared && (reads.captured || reads.values.is_empty()) {
        return None;
    }
    let spans_known = heads.attempt.span.is_unspanned()
        || heads.declarations.iter().any(|span| span.is_unspanned());
    let removed = removed_callees(statements, at, heads.attempt);
    (!spans_known).then(|| Plan {
        declarations: heads.declarations,
        declared,
        values: if declared { Vec::new() } else { reads.values },
        removed,
    })
}
