use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::{AssignmentOperator, LogicalOperator, UnaryOperator};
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

fn and_parts<'k, 'a>(expression: &'k Expression<'a>, parts: &mut Vec<&'k Expression<'a>>) {
    match expression.without_parentheses() {
        Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::And => {
            and_parts(&logical.left, parts);
            parts.push(&logical.right);
        }
        other => parts.push(other),
    }
}

fn is_return_of(expression: &Expression<'_>, iterator: SymbolId, scoping: &Scoping) -> bool {
    match expression.without_parentheses() {
        Expression::StaticMemberExpression(member) => {
            !member.optional
                && member.property.name.as_str() == "return"
                && is_symbol(&member.object, iterator, scoping)
        }
        Expression::ComputedMemberExpression(member) => {
            !member.optional
                && matches!(&member.expression, Expression::StringLiteral(key) if key.value.as_str() == Some("return"))
                && is_symbol(&member.object, iterator, scoping)
        }
        _ => false,
    }
}

fn assigns_return(
    expression: &Expression<'_>,
    holder: SymbolId,
    iterator: SymbolId,
    scoping: &Scoping,
) -> bool {
    matches!(expression.without_parentheses(),
        Expression::AssignmentExpression(assign)
            if assign.operator == AssignmentOperator::Assign
                && matches!(&assign.left, AssignmentTarget::AssignmentTargetIdentifier(id)
                    if resolves_to(id, holder, scoping))
                && is_return_of(&assign.right, iterator, scoping))
}

fn calls_return(
    expression: &Expression<'_>,
    holder: SymbolId,
    iterator: SymbolId,
    scoping: &Scoping,
) -> bool {
    matches!(expression.without_parentheses(),
        Expression::CallExpression(call)
            if !call.optional
                && is_member(&call.callee, holder, "call", scoping)
                && matches!(call.arguments.as_slice(), [Argument::Identifier(id)]
                    if resolves_to(id, iterator, scoping)))
}

fn sole_use(symbol: SymbolId, uses: usize, scoping: &Scoping) -> bool {
    scoping.symbol_redeclarations(symbol).is_empty() && references(symbol, scoping) == uses
}

fn close_chain<'k, 'a>(statement: &'k Statement<'a>) -> Option<Vec<&'k Expression<'a>>> {
    let mut parts = Vec::new();
    match statement {
        Statement::ExpressionStatement(statement) => and_parts(&statement.expression, &mut parts),
        Statement::IfStatement(guard) if guard.alternate.is_none() => {
            and_parts(&guard.test, &mut parts);
            let called = match &guard.consequent {
                Statement::BlockStatement(block) => match block.body.as_slice() {
                    [Statement::ExpressionStatement(only)] => &only.expression,
                    _ => return None,
                },
                Statement::ExpressionStatement(only) => &only.expression,
                _ => return None,
            };
            parts.push(called);
        }
        _ => return None,
    }
    Some(parts)
}

fn close_declarators<'k, 'a>(
    statements: &'k [Statement<'a>],
) -> Option<Vec<&'k VariableDeclarator<'a>>> {
    statements
        .iter()
        .map(var_declarators)
        .collect::<Option<Vec<_>>>()
        .map(|lists| lists.into_iter().flatten().collect())
}

fn inline_closes(finalizer: &BlockStatement<'_>, heads: &Heads<'_, '_>, scoping: &Scoping) -> bool {
    let Some((last, declarations)) = finalizer.body.split_last() else {
        return false;
    };
    let Some(declared) = close_declarators(declarations) else {
        return false;
    };
    let [copy, holder] = declared.as_slice() else {
        return false;
    };
    let (Some(copy_symbol), Some(holder_symbol)) = (declared_symbol(copy), declared_symbol(holder))
    else {
        return false;
    };
    let copies_key = copy
        .init
        .as_ref()
        .is_some_and(|init| is_symbol(init, heads.key, scoping));
    let Some(parts) = close_chain(last) else {
        return false;
    };
    let shaped = matches!(parts.as_slice(), [copied, not_done, assigned, called]
        if is_symbol(copied, copy_symbol, scoping)
            && matches!(not_done.without_parentheses(), Expression::UnaryExpression(unary)
                if unary.operator == UnaryOperator::LogicalNot
                    && is_member(&unary.argument, copy_symbol, "done", scoping))
            && assigns_return(assigned, holder_symbol, heads.iterator, scoping)
            && calls_return(called, holder_symbol, heads.iterator, scoping));
    copies_key
        && holder.init.is_none()
        && shaped
        && sole_use(copy_symbol, 2, scoping)
        && sole_use(holder_symbol, 2, scoping)
}

fn closes(
    attempt: &TryStatement<'_>,
    heads: &Heads<'_, '_>,
    roles: &Roles<'_>,
    scoping: &Scoping,
) -> Option<usize> {
    let finalizer = attempt.finalizer.as_ref()?;
    if attempt.handler.is_some() {
        return None;
    }
    if inline_closes(finalizer, heads, scoping) {
        return Some(2);
    }
    let [Statement::ExpressionStatement(statement)] = finalizer.body.as_slice() else {
        return None;
    };
    let Expression::CallExpression(call) = statement.expression.without_parentheses() else {
        return None;
    };
    let arguments: Vec<&Expression<'_>> = call
        .arguments
        .iter()
        .filter_map(Argument::as_expression)
        .collect();
    let fits = !call.optional
        && roles.calls(&call.callee, roles.close, scoping)
        && matches!(arguments.as_slice(), [iterator, key]
            if is_symbol(iterator, heads.iterator, scoping) && is_symbol(key, heads.key, scoping));
    fits.then_some(1)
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

fn is_not_done(expression: &Expression<'_>, key: SymbolId, scoping: &Scoping) -> bool {
    matches!(expression.without_parentheses(),
        Expression::UnaryExpression(unary)
            if unary.operator == UnaryOperator::LogicalNot
                && is_member(&unary.argument, key, "done", scoping))
}

fn tested<'k, 'a>(
    for_loop: &'k ForStatement<'a>,
    key: SymbolId,
    scoping: &Scoping,
) -> Option<Option<&'k Expression<'a>>> {
    let test = for_loop.test.as_ref()?;
    if is_not_done(test, key, scoping) {
        return Some(None);
    }
    let Expression::LogicalExpression(logical) = test.without_parentheses() else {
        return None;
    };
    (logical.operator == LogicalOperator::And && is_not_done(&logical.left, key, scoping))
        .then_some(Some(&logical.right))
}

fn steps<'k, 'a>(
    for_loop: &'k ForStatement<'a>,
    heads: &Heads<'_, '_>,
    scoping: &Scoping,
) -> Option<Option<&'k Expression<'a>>> {
    let update = matches!(for_loop.update.as_ref().map(Expression::without_parentheses),
        Some(Expression::AssignmentExpression(assign))
            if assign.operator == AssignmentOperator::Assign
                && matches!(&assign.left, AssignmentTarget::AssignmentTargetIdentifier(id)
                    if resolves_to(id, heads.key, scoping))
                && is_next(&assign.right, heads.iterator, scoping));
    if for_loop.init.is_some() || !update {
        return None;
    }
    tested(for_loop, heads.key, scoping)
}

fn body_fits(body: &Statement<'_>, guarded: bool) -> bool {
    match body {
        Statement::BlockStatement(_) => true,
        Statement::EmptyStatement(_) => guarded,
        _ => false,
    }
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
    let close_reads = closes(heads.attempt, &heads, roles, scoping)?;
    let guard = steps(for_loop, &heads, scoping)?;
    if !body_fits(&for_loop.body, guard.is_some()) {
        return None;
    }
    let mut reads = Walk::values(heads.key, scoping);
    if let Some(guard) = guard {
        reads.visit_expression(guard);
    }
    reads.visit_statement(&for_loop.body);
    let accounted_key = 3 + reads.values.len() + reads.other;
    let clean = reads.other == 0
        && references(heads.iterator, scoping)
            == close_reads + if heads.reassigned { 4 } else { 2 }
        && references(heads.key, scoping) == accounted_key;
    if !clean {
        return None;
    }
    let declared = guard.is_none() && declares_value(&for_loop.body, heads.key, scoping);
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
