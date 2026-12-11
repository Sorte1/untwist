use oxc_allocator::{GetAllocator, TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span, SPAN};
use oxc_str::Ident;
use oxc_syntax::operator::{BinaryOperator, LogicalOperator, UnaryOperator};
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::Cx;

use super::global::{is_site, is_user};
use super::loops::{plan_at, Plan};
use super::runtime::{Key, Role, Runtime};
use super::walk::Walk;

pub struct Roles<'r> {
    pub runtime: &'r Runtime,
    pub make: Option<&'r Key>,
    pub close: Option<&'r Key>,
    pub from: Option<&'r Key>,
}

pub(super) fn unsequenced<'k, 'a>(expression: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
    match expression.without_parentheses() {
        Expression::SequenceExpression(sequence) => match sequence.expressions.as_slice() {
            [Expression::NumericLiteral(_), last] => Some(last),
            _ => None,
        },
        other => Some(other),
    }
}

impl Roles<'_> {
    pub fn calls(&self, callee: &Expression<'_>, key: Option<&Key>, scoping: &Scoping) -> bool {
        match (key, unsequenced(callee)) {
            (Some(key), Some(callee)) => is_site(callee, key, self.runtime, scoping),
            _ => false,
        }
    }
}

fn is_from_call(expression: &Expression<'_>, roles: &Roles<'_>, scoping: &Scoping) -> bool {
    let Expression::CallExpression(call) = expression.without_parentheses() else {
        return false;
    };
    let one = matches!(call.arguments.as_slice(), [argument] if argument.is_expression());
    one && !call.optional && roles.calls(&call.callee, roles.from, scoping)
}

pub fn helper_callees(call: &CallExpression<'_>) -> Vec<Span> {
    call.arguments
        .iter()
        .filter_map(|argument| {
            match argument
                .as_expression()
                .map(Expression::without_parentheses)
            {
                Some(Expression::CallExpression(helper)) => {
                    unsequenced(&helper.callee).map(GetSpan::span)
                }
                _ => None,
            }
        })
        .collect()
}

pub fn apply_site(call: &CallExpression<'_>, roles: &Roles<'_>, scoping: &Scoping) -> bool {
    let Expression::StaticMemberExpression(member) = call.callee.without_parentheses() else {
        return false;
    };
    let shaped = !call.optional
        && !member.optional
        && member.property.name.as_str() == "apply"
        && !call.span.is_unspanned();
    let [this, list] = call.arguments.as_slice() else {
        return false;
    };
    shaped
        && this.is_expression()
        && list
            .as_expression()
            .is_some_and(|list| is_from_call(list, roles, scoping))
}

pub fn applied_helper(call: &CallExpression<'_>) -> Option<Span> {
    match call
        .arguments
        .get(1)?
        .as_expression()?
        .without_parentheses()
    {
        Expression::CallExpression(helper) => unsequenced(&helper.callee).map(GetSpan::span),
        _ => None,
    }
}

fn apply_spread<'a>(call: &mut CallExpression<'a>, cx: &Cx<'a, '_>) -> Option<()> {
    let list = call.arguments.get_mut(1)?.as_expression_mut()?;
    let taken = std::mem::replace(list, Expression::new_null_literal(SPAN, cx));
    let mut elements = AVec::new_in(cx);
    let Expression::CallExpression(helper) = unwrap_parens(taken) else {
        return None;
    };
    let argument = helper.unbox().arguments.into_iter().next()?;
    let value = unwrap_parens(Expression::try_from(argument).ok()?);
    elements.push(ArrayExpressionElement::new_spread_element(SPAN, value, cx));
    *list = Expression::new_array_expression(SPAN, elements, cx);
    Some(())
}

pub fn spread_site(call: &CallExpression<'_>, roles: &Roles<'_>, scoping: &Scoping) -> bool {
    let Expression::StaticMemberExpression(member) = call.callee.without_parentheses() else {
        return false;
    };
    if call.optional || member.optional || member.property.name.as_str() != "concat" {
        return false;
    }
    if !matches!(
        member.object.without_parentheses(),
        Expression::ArrayExpression(_)
    ) {
        return false;
    }
    let mut helpers = 0;
    let all = call
        .arguments
        .iter()
        .all(|argument| match argument.as_expression() {
            Some(Expression::ArrayExpression(_)) => true,
            Some(expression) if is_from_call(expression, roles, scoping) => {
                helpers += 1;
                true
            }
            _ => false,
        });
    all && helpers > 0 && !call.span.is_unspanned()
}

fn unwrap_parens(expression: Expression<'_>) -> Expression<'_> {
    match expression {
        Expression::ParenthesizedExpression(inner) => unwrap_parens(inner.unbox().expression),
        other => other,
    }
}

fn elements_of<'a>(
    expression: Expression<'a>,
    elements: &mut AVec<'a, ArrayExpressionElement<'a>>,
    cx: &Cx<'a, '_>,
) -> Option<()> {
    match unwrap_parens(expression) {
        Expression::ArrayExpression(array) => elements.extend(array.unbox().elements),
        Expression::CallExpression(call) => {
            let argument = call.unbox().arguments.into_iter().next()?;
            let value = unwrap_parens(Expression::try_from(argument).ok()?);
            elements.push(ArrayExpressionElement::new_spread_element(SPAN, value, cx));
        }
        _ => return None,
    }
    Some(())
}

pub fn spread<'a>(node: &mut Expression<'a>, cx: &Cx<'a, '_>) -> Option<()> {
    if let Expression::CallExpression(call) = node {
        if matches!(call.callee.without_parentheses(), Expression::StaticMemberExpression(member)
            if member.property.name.as_str() == "apply")
        {
            return apply_spread(call, cx);
        }
    }
    let span = node.span();
    let Expression::CallExpression(call) =
        std::mem::replace(node, Expression::new_null_literal(SPAN, cx))
    else {
        return None;
    };
    let call = call.unbox();
    let Expression::StaticMemberExpression(member) = unwrap_parens(call.callee) else {
        return None;
    };
    let mut elements = AVec::new_in(cx);
    elements_of(member.unbox().object, &mut elements, cx)?;
    for argument in call.arguments {
        elements_of(Expression::try_from(argument).ok()?, &mut elements, cx)?;
    }
    *node = Expression::new_array_expression(span, elements, cx);
    Some(())
}

fn first_left<'a>(body: &mut Statement<'a>, cx: &Cx<'a, '_>) -> Option<ForStatementLeft<'a>> {
    let Statement::BlockStatement(block) = body else {
        return None;
    };
    let Statement::VariableDeclaration(declaration) = block.body.first_mut()? else {
        return None;
    };
    let first = declaration.declarations.remove(0);
    let kind = declaration.kind;
    let emptied = declaration.declarations.is_empty();
    if emptied {
        block.body.remove(0);
    }
    let declarator = VariableDeclarator::new(SPAN, first.id, None, None, false, cx);
    let declaration =
        VariableDeclaration::boxed(SPAN, kind, AVec::from_iter_in([declarator], cx), false, cx);
    Some(ForStatementLeft::VariableDeclaration(declaration))
}

fn named_left<'a>(name: Ident<'a>, cx: &Cx<'a, '_>) -> ForStatementLeft<'a> {
    let id = BindingPattern::new_binding_identifier(SPAN, name, cx);
    let declarator = VariableDeclarator::new(SPAN, id, None, None, false, cx);
    ForStatementLeft::VariableDeclaration(VariableDeclaration::boxed(
        SPAN,
        VariableDeclarationKind::Const,
        AVec::from_iter_in([declarator], cx),
        false,
        cx,
    ))
}

fn take_source<'a>(statement: &mut Statement<'a>, cx: &Cx<'a, '_>) -> Option<Expression<'a>> {
    let init = match statement {
        Statement::VariableDeclaration(declaration) => {
            declaration.declarations.first_mut()?.init.as_mut()?
        }
        Statement::ExpressionStatement(statement) => match &mut statement.expression {
            Expression::AssignmentExpression(assign) => &mut assign.right,
            _ => return None,
        },
        _ => return None,
    };
    let Expression::CallExpression(call) = init else {
        return None;
    };
    let argument = call.arguments.pop()?;
    call.arguments
        .push(Argument::from(Expression::new_null_literal(SPAN, cx)));
    Expression::try_from(argument).ok().map(unwrap_parens)
}

struct Renamed<'p, 'c, 'a, 'x> {
    spans: &'p [Span],
    name: Ident<'a>,
    cx: &'c Cx<'a, 'x>,
}

impl<'a> VisitMut<'a> for Renamed<'_, '_, 'a, '_> {
    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        let span = it.span();
        if matches!(it, Expression::StaticMemberExpression(_)) && self.spans.contains(&span) {
            *it = Expression::new_identifier(span, self.name, self.cx);
            return;
        }
        walk_mut::walk_expression(self, it);
    }
}

fn take_guard<'a>(for_loop: &mut ForStatement<'a>, cx: &Cx<'a, '_>) -> Option<Expression<'a>> {
    let test = for_loop.test.as_mut()?;
    match test.without_parentheses_mut() {
        Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::And => {
            Some(logical.right.take_in(cx))
        }
        _ => None,
    }
}

fn negated<'a>(guard: Expression<'a>, cx: &Cx<'a, '_>) -> Expression<'a> {
    match guard.into_inner_expression() {
        Expression::BinaryExpression(mut binary) if binary.operator.is_equality() => {
            binary.operator = match binary.operator {
                BinaryOperator::StrictInequality => BinaryOperator::StrictEquality,
                BinaryOperator::StrictEquality => BinaryOperator::StrictInequality,
                BinaryOperator::Inequality => BinaryOperator::Equality,
                _ => BinaryOperator::Inequality,
            };
            Expression::BinaryExpression(binary)
        }
        other => Expression::new_unary_expression(SPAN, UnaryOperator::LogicalNot, other, cx),
    }
}

fn guarded<'a>(body: Statement<'a>, guard: Expression<'a>, cx: &Cx<'a, '_>) -> Statement<'a> {
    let at = guard.span();
    let exit = Statement::new_if_statement(
        at,
        negated(guard, cx),
        Statement::new_break_statement(at, None, cx),
        None,
        cx,
    );
    match body {
        Statement::BlockStatement(mut block) => {
            block.body.insert(0, exit);
            Statement::BlockStatement(block)
        }
        _ => exit,
    }
}

pub fn apply_plan<'a>(
    statements: &mut AVec<'a, Statement<'a>>,
    at: usize,
    (plan, name): (&Plan, Option<Ident<'a>>),
    cx: &Cx<'a, '_>,
) -> Option<()> {
    let attempt_at = at + plan.declarations.len();
    let source = take_source(statements.get_mut(at)?, cx)?;
    let placeholder = Statement::new_empty_statement(SPAN, cx);
    let Statement::TryStatement(attempt) =
        std::mem::replace(statements.get_mut(attempt_at)?, placeholder)
    else {
        return None;
    };
    let mut slot = attempt.unbox().block.unbox().body.pop()?;
    let looped = match &mut slot {
        Statement::LabeledStatement(labeled) => &mut labeled.body,
        other => other,
    };
    let Statement::ForStatement(for_loop) = looped else {
        return None;
    };
    let span = for_loop.span;
    let scope = for_loop.scope_id.get()?;
    let mut body = std::mem::replace(&mut for_loop.body, Statement::new_empty_statement(SPAN, cx));
    if let Some(mut guard) = take_guard(for_loop, cx) {
        if let Some(name) = name {
            Renamed {
                spans: &plan.values,
                name,
                cx,
            }
            .visit_expression(&mut guard);
        }
        body = guarded(body, guard, cx);
    }
    let left = match name {
        Some(name) => named_left(name, cx),
        None => first_left(&mut body, cx)?,
    };
    *looped =
        Statement::new_for_of_statement_with_scope_id(span, false, left, source, body, scope, cx);
    *statements.get_mut(attempt_at)? = slot;
    for _ in 0..plan.declarations.len() {
        statements.remove(at);
    }
    Some(())
}

pub struct Pending {
    pub plans: Vec<Plan>,
    pub names: Vec<Option<String>>,
    pub values: FxHashMap<Span, usize>,
    pub spreads: FxHashSet<Span>,
    pub removed: FxHashSet<Span>,
}

fn invent(plans: &[Plan], cx: &mut Cx<'_, '_>) -> Option<Vec<Option<String>>> {
    plans
        .iter()
        .map(|plan| {
            if plan.declared {
                return Some(None);
            }
            cx.invent_name("value").map(Some)
        })
        .collect()
}

fn gather(
    program: &Program<'_>,
    roles: &Roles<'_>,
    scoping: &Scoping,
) -> (Vec<Plan>, FxHashSet<Span>, Vec<Span>) {
    let mut found = Walk::collect(roles, scoping);
    let mut plans = Vec::new();
    for (at, statement) in program.body.iter().enumerate() {
        if !is_user(statement, roles.runtime) {
            continue;
        }
        if let Some(plan) = plan_at(&program.body, at, roles, scoping) {
            plans.push(plan);
        }
        found.visit_statement(statement);
        plans.append(&mut found.plans);
    }
    (plans, found.spreads, found.removed)
}

pub fn prepare(program: &Program<'_>, runtime: &Runtime, cx: &mut Cx<'_, '_>) -> Option<Pending> {
    let roles = Roles {
        runtime,
        make: runtime.usable(Role::MakeIterator),
        close: runtime.usable(Role::IteratorClose),
        from: runtime.usable(Role::ArrayFromIterable),
    };
    if roles.from.is_none() && roles.make.is_none() {
        return None;
    }
    let (plans, spreads, spread_callees) = gather(program, &roles, cx.scoping());
    if plans.is_empty() && spreads.is_empty() {
        return None;
    }
    let names = invent(&plans, cx)?;
    let values = plans
        .iter()
        .enumerate()
        .filter(|(index, _)| names[*index].is_some())
        .flat_map(|(index, plan)| plan.values.iter().map(move |span| (*span, index)))
        .collect();
    let removed = plans
        .iter()
        .flat_map(|plan| plan.removed.iter().copied())
        .chain(spread_callees)
        .collect();
    Some(Pending {
        plans,
        names,
        values,
        spreads,
        removed,
    })
}

fn ident<'a>(name: &str, cx: &Cx<'a, '_>) -> Ident<'a> {
    let text: &'a str = GetAllocator::allocator(cx).alloc_str(name);
    Ident::from(text)
}

pub fn enter_statements<'a>(
    pending: &Pending,
    statements: &mut AVec<'a, Statement<'a>>,
    cx: &Cx<'a, '_>,
) -> usize {
    let mut count = 0;
    let mut at = 0;
    while at < statements.len() {
        let span = statements[at].span();
        let found = pending
            .plans
            .iter()
            .position(|plan| plan.declarations.first() == Some(&span));
        if let Some(index) = found {
            let name = pending.names[index].as_deref().map(|name| ident(name, cx));
            if apply_plan(statements, at, (&pending.plans[index], name), cx).is_some() {
                count += 1;
            }
        }
        at += 1;
    }
    count
}

pub fn enter_expression<'a>(
    pending: &Pending,
    node: &mut Expression<'a>,
    cx: &Cx<'a, '_>,
) -> usize {
    let span = node.span();
    if let Some(index) = pending.values.get(&span) {
        if let (Expression::StaticMemberExpression(_), Some(name)) =
            (&*node, &pending.names[*index])
        {
            *node = Expression::new_identifier(span, ident(name, cx), cx);
            return 0;
        }
    }
    let spread_here =
        matches!(node, Expression::CallExpression(call) if pending.spreads.contains(&call.span));
    usize::from(spread_here && spread(node, cx).is_some())
}
