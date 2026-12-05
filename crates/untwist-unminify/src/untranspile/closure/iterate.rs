use oxc_allocator::{GetAllocator, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk, walk_mut, Visit, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span, SPAN};
use oxc_str::Ident;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::Cx;

use super::global::{is_site, is_user};
use super::loops::{plan_at, Plan};
use super::runtime::{Key, Role, Runtime};

pub struct Roles<'r> {
    pub runtime: &'r Runtime,
    pub make: Option<&'r Key>,
    pub close: Option<&'r Key>,
    pub from: Option<&'r Key>,
}

fn unsequenced<'k, 'a>(expression: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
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

fn spread_site(call: &CallExpression<'_>, roles: &Roles<'_>, scoping: &Scoping) -> bool {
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

struct Collect<'r, 's> {
    roles: &'r Roles<'r>,
    scoping: &'s Scoping,
    plans: Vec<Plan>,
    spreads: FxHashSet<Span>,
}

impl Collect<'_, '_> {
    fn list(&mut self, statements: &[Statement<'_>]) {
        for at in 0..statements.len() {
            if let Some(plan) = plan_at(statements, at, self.roles, self.scoping) {
                self.plans.push(plan);
            }
        }
    }
}

impl<'a> Visit<'a> for Collect<'_, '_> {
    fn visit_statements(&mut self, it: &AVec<'a, Statement<'a>>) {
        self.list(it);
        walk::walk_statements(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if spread_site(it, self.roles, self.scoping) {
            self.spreads.insert(it.span);
        }
        walk::walk_call_expression(self, it);
    }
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

fn spread<'a>(node: &mut Expression<'a>, cx: &Cx<'a, '_>) -> Option<()> {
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
    let emptied = declaration.declarations.is_empty();
    if emptied {
        block.body.remove(0);
    }
    let declarator = VariableDeclarator::new(SPAN, first.id, None, None, false, cx);
    let declaration = VariableDeclaration::boxed(
        SPAN,
        VariableDeclarationKind::Var,
        AVec::from_iter_in([declarator], cx),
        false,
        cx,
    );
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
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    let init = declaration.declarations.first_mut()?.init.as_mut()?;
    let Expression::CallExpression(call) = init else {
        return None;
    };
    let argument = call.arguments.pop()?;
    call.arguments
        .push(Argument::from(Expression::new_null_literal(SPAN, cx)));
    Expression::try_from(argument).ok().map(unwrap_parens)
}

struct Apply<'p, 'c, 'a, 'x> {
    plans: &'p [Plan],
    names: &'p [Option<Ident<'a>>],
    values: FxHashMap<Span, Ident<'a>>,
    spreads: &'p FxHashSet<Span>,
    cx: &'c Cx<'a, 'x>,
    count: usize,
}

impl<'a> Apply<'_, '_, 'a, '_> {
    fn apply_at(
        &mut self,
        statements: &mut AVec<'a, Statement<'a>>,
        at: usize,
        index: usize,
    ) -> Option<()> {
        let plan = self.plans.get(index)?;
        let attempt_at = at + plan.declarations.len();
        let source = take_source(statements.get_mut(at)?, self.cx)?;
        let placeholder = Statement::new_empty_statement(SPAN, self.cx);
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
        let mut body = std::mem::replace(
            &mut for_loop.body,
            Statement::new_empty_statement(SPAN, self.cx),
        );
        let left = match self.names.get(index).copied().flatten() {
            Some(name) => named_left(name, self.cx),
            None => first_left(&mut body, self.cx)?,
        };
        *looped = Statement::new_for_of_statement_with_scope_id(
            span, false, left, source, body, scope, self.cx,
        );
        *statements.get_mut(attempt_at)? = slot;
        for _ in 0..plan.declarations.len() {
            statements.remove(at);
        }
        Some(())
    }
}

impl<'a> VisitMut<'a> for Apply<'_, '_, 'a, '_> {
    fn visit_statements(&mut self, it: &mut AVec<'a, Statement<'a>>) {
        walk_mut::walk_statements(self, it);
        let mut at = 0;
        while at < it.len() {
            let span = it[at].span();
            let found = self
                .plans
                .iter()
                .position(|plan| plan.declarations.first() == Some(&span));
            if let Some(index) = found {
                if self.apply_at(it, at, index).is_some() {
                    self.count += 1;
                }
            }
            at += 1;
        }
    }

    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        if let Some(name) = self.values.get(&it.span()).copied() {
            if matches!(it, Expression::StaticMemberExpression(_)) {
                *it = Expression::new_identifier(it.span(), name, self.cx);
                return;
            }
        }
        walk_mut::walk_expression(self, it);
        if matches!(it, Expression::CallExpression(call) if self.spreads.contains(&call.span))
            && spread(it, self.cx).is_some()
        {
            self.count += 1;
        }
    }
}

fn collect(
    program: &Program<'_>,
    roles: &Roles<'_>,
    scoping: &Scoping,
) -> (Vec<Plan>, FxHashSet<Span>) {
    let mut found = Collect {
        roles,
        scoping,
        plans: Vec::new(),
        spreads: FxHashSet::default(),
    };
    let user: Vec<usize> = program
        .body
        .iter()
        .enumerate()
        .filter(|(_, statement)| is_user(statement, roles.runtime))
        .map(|(at, _)| at)
        .collect();
    for at in &user {
        if let Some(plan) = plan_at(&program.body, *at, roles, scoping) {
            found.plans.push(plan);
        }
        if let Some(statement) = program.body.get(*at) {
            found.visit_statement(statement);
        }
    }
    (found.plans, found.spreads)
}

fn invent<'a>(plans: &[Plan], cx: &mut Cx<'a, '_>) -> Option<Vec<Option<Ident<'a>>>> {
    plans
        .iter()
        .map(|plan| {
            if plan.declared {
                return Some(None);
            }
            let name = cx.invent_name("value")?;
            let text: &'a str = GetAllocator::allocator(&*cx).alloc_str(&name);
            Some(Some(Ident::from(text)))
        })
        .collect()
}

pub fn rewrite<'a>(program: &mut Program<'a>, runtime: &Runtime, cx: &mut Cx<'a, '_>) -> usize {
    let roles = Roles {
        runtime,
        make: runtime.usable(Role::MakeIterator),
        close: runtime.usable(Role::IteratorClose),
        from: runtime.usable(Role::ArrayFromIterable),
    };
    if roles.from.is_none() && (roles.make.is_none() || roles.close.is_none()) {
        return 0;
    }
    let (plans, spreads) = collect(program, &roles, cx.scoping());
    if plans.is_empty() && spreads.is_empty() {
        return 0;
    }
    let Some(names) = invent(&plans, cx) else {
        return 0;
    };
    let values = plans
        .iter()
        .zip(&names)
        .filter_map(|(plan, name)| Some((plan, (*name)?)))
        .flat_map(|(plan, name)| plan.values.iter().map(move |span| (*span, name)))
        .collect();
    let mut apply = Apply {
        plans: &plans,
        names: &names,
        values,
        spreads: &spreads,
        cx,
        count: 0,
    };
    let user: Vec<bool> = program
        .body
        .iter()
        .map(|statement| is_user(statement, runtime))
        .collect();
    let mut body = std::mem::replace(&mut program.body, AVec::new_in(apply.cx));
    for (statement, user) in body.iter_mut().zip(&user) {
        if *user {
            apply.visit_statement(statement);
        }
    }
    let mut at = 0;
    while at < body.len() {
        let span = body[at].span();
        if let Some(index) = plans
            .iter()
            .position(|plan| plan.declarations.first() == Some(&span))
        {
            if apply.apply_at(&mut body, at, index).is_some() {
                apply.count += 1;
            }
        }
        at += 1;
    }
    program.body = body;
    apply.count
}
