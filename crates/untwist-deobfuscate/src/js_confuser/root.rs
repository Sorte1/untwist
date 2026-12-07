use oxc_allocator::Vec as ArenaVec;
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::scope::ScopeId;

fn packed_call<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k Function<'a>> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::CallExpression(call) = statement.expression.without_parentheses() else {
        return None;
    };
    match call.callee.without_parentheses() {
        Expression::FunctionExpression(f) if !call.optional && !f.r#async && !f.generator => {
            Some(f)
        }
        _ => None,
    }
}

pub(super) fn packed<'k, 'a>(program: &'k Program<'a>) -> Option<&'k Function<'a>> {
    match program.body.as_slice() {
        [only] => packed_call(only).filter(|f| f.body.is_some()),
        _ => None,
    }
}

pub(super) fn body<'k, 'a>(program: &'k Program<'a>) -> &'k [Statement<'a>] {
    match packed(program).and_then(|f| f.body.as_deref()) {
        Some(body) => &body.statements,
        None => &program.body,
    }
}

fn packed_mut<'k, 'a>(
    statement: &'k mut Statement<'a>,
) -> Option<&'k mut ArenaVec<'a, Statement<'a>>> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::CallExpression(call) = statement.expression.without_parentheses_mut() else {
        return None;
    };
    if call.optional {
        return None;
    }
    match call.callee.without_parentheses_mut() {
        Expression::FunctionExpression(f) if !f.r#async && !f.generator => {
            f.body.as_mut().map(|body| &mut body.statements)
        }
        _ => None,
    }
}

fn packed_body_mut<'k, 'a>(
    program: &'k mut Program<'a>,
) -> Option<&'k mut ArenaVec<'a, Statement<'a>>> {
    match program.body.as_mut_slice() {
        [only] => packed_mut(only),
        _ => None,
    }
}

pub(super) fn with_body_mut<'a, R>(
    program: &mut Program<'a>,
    edit: impl FnOnce(&mut ArenaVec<'a, Statement<'a>>) -> R,
) -> R {
    match packed_body_mut(program) {
        Some(body) => edit(body),
        None => edit(&mut program.body),
    }
}

pub(super) fn scope(program: &Program<'_>, scoping: &Scoping) -> ScopeId {
    packed(program)
        .and_then(|f| f.scope_id.get())
        .unwrap_or_else(|| scoping.root_scope_id())
}

pub(super) fn span(program: &Program<'_>) -> oxc_span::Span {
    packed(program)
        .and_then(|f| f.body.as_deref())
        .map_or(program.span, |body| body.span)
}
