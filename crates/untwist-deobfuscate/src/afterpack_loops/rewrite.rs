use oxc_allocator::{TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, VisitMut};
use oxc_span::{Span, SPAN};
use rustc_hash::FxHashMap;
use untwist_core::pass::Cx;

use super::helpers::{Kind, Sentinels};
use super::settle::Settle;
use super::sites::{iterable_literal, Site, ITERATED};
use crate::hooked::{Hooks, HooksMut};

pub(super) struct Rewrite<'c, 'a, 'x> {
    cx: &'c Cx<'a, 'x>,
    sites: FxHashMap<Span, Site>,
    changes: usize,
}

pub(super) fn call_of<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k CallExpression<'a>> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    match statement.expression.without_parentheses() {
        Expression::CallExpression(call) => Some(call),
        _ => None,
    }
}

pub(super) fn returned_call<'k, 'a>(
    statement: &'k Statement<'a>,
) -> Option<&'k CallExpression<'a>> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    let [declarator] = declaration.declarations.as_slice() else {
        return None;
    };
    match declarator.init.as_ref()?.without_parentheses() {
        Expression::CallExpression(call) => Some(call),
        _ => None,
    }
}

fn into_returned_call(statement: Statement<'_>) -> Option<CallExpression<'_>> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    let declarator = declaration.unbox().declarations.into_iter().next()?;
    match stripped(declarator.init?) {
        Expression::CallExpression(call) => Some(call.unbox()),
        _ => None,
    }
}

fn suspends(expr: &Expression<'_>) -> bool {
    let mut found = false;
    let mut expression = |it: &Expression<'_>| {
        found |= matches!(
            it,
            Expression::YieldExpression(_) | Expression::AwaitExpression(_)
        );
    };
    Hooks {
        expression: Some(&mut expression),
        ..Hooks::default()
    }
    .visit_expression(expr);
    found
}

fn stripped(mut expr: Expression<'_>) -> Expression<'_> {
    while let Expression::ParenthesizedExpression(paren) = expr {
        expr = paren.unbox().expression;
    }
    expr
}

fn into_call(statement: Statement<'_>) -> Option<CallExpression<'_>> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    match stripped(statement.unbox().expression) {
        Expression::CallExpression(call) => Some(call.unbox()),
        _ => None,
    }
}

fn into_arrow(expr: Expression<'_>) -> Option<ArrowFunctionExpression<'_>> {
    match stripped(expr) {
        Expression::ArrowFunctionExpression(arrow) => Some(arrow.unbox()),
        _ => None,
    }
}

fn arguments(call: CallExpression<'_>) -> Vec<Expression<'_>> {
    call.arguments
        .into_iter()
        .filter(|argument| !argument.is_spread())
        .map(|argument| argument.into_expression())
        .collect()
}

fn into_body(arrow: ArrowFunctionExpression<'_>) -> Vec<Statement<'_>> {
    arrow
        .body
        .into_function_body()
        .map(|body| body.unbox().statements.into_iter().collect())
        .unwrap_or_default()
}

fn expression_of(arrow: ArrowFunctionExpression<'_>) -> Option<Expression<'_>> {
    arrow.is_expression().then(|| arrow.body.into_expression())
}

impl<'c, 'a, 'x> Rewrite<'c, 'a, 'x> {
    pub(super) fn new(cx: &'c Cx<'a, 'x>, sites: FxHashMap<Span, Site>) -> Self {
        Rewrite {
            cx,
            sites,
            changes: 0,
        }
    }

    fn block(&self, statements: Vec<Statement<'a>>) -> Statement<'a> {
        Statement::new_block_statement(SPAN, AVec::from_iter_in(statements, self.cx), self.cx)
    }

    fn settled(&self, sentinels: Sentinels, value: Expression<'a>, out: &mut Vec<Statement<'a>>) {
        Settle {
            cx: self.cx,
            sentinels,
        }
        .emit(value, out);
    }

    fn step(
        &self,
        arrow: ArrowFunctionExpression<'a>,
        sentinels: Sentinels,
    ) -> Option<Statement<'a>> {
        if arrow.is_expression() {
            let mut statements = Vec::new();
            self.settled(sentinels, arrow.body.into_expression(), &mut statements);
            return Some(self.block(statements));
        }
        let statements = self.settled_tail(into_body(arrow), sentinels)?;
        Some(self.block(statements))
    }

    fn settled_branch(&self, branch: Statement<'a>, sentinels: Sentinels) -> Option<Statement<'a>> {
        let statements = match branch {
            Statement::BlockStatement(block) => block.unbox().body.into_iter().collect(),
            other => vec![other],
        };
        Some(self.block(self.settled_tail(statements, sentinels)?))
    }

    fn settled_tail(
        &self,
        mut statements: Vec<Statement<'a>>,
        sentinels: Sentinels,
    ) -> Option<Vec<Statement<'a>>> {
        match statements.pop()? {
            Statement::ReturnStatement(ret) => {
                let value = ret.unbox().argument?;
                self.settled(sentinels, value, &mut statements);
            }
            Statement::IfStatement(branch) => {
                let branch = branch.unbox();
                let consequent = self.settled_branch(branch.consequent, sentinels)?;
                let alternate = self.settled_branch(branch.alternate?, sentinels)?;
                statements.push(Statement::new_if_statement(
                    branch.span,
                    branch.test,
                    consequent,
                    Some(alternate),
                    self.cx,
                ));
            }
            _ => return None,
        }
        Some(statements)
    }

    fn param(&self, arrow: &mut ArrowFunctionExpression<'a>) -> Option<BindingPattern<'a>> {
        let mut items = arrow.params.items.take_in(self.cx);
        let first = items.drain(..).next()?;
        Some(first.pattern)
    }

    fn declared(
        &self,
        pattern: BindingPattern<'a>,
        init: Option<Expression<'a>>,
    ) -> AVec<'a, VariableDeclarator<'a>> {
        let declarator = VariableDeclarator::new(SPAN, pattern, None, init, false, self.cx);
        AVec::from_array_in([declarator], self.cx)
    }

    fn each(
        &self,
        call: CallExpression<'a>,
        kind: Kind,
        sentinels: Sentinels,
    ) -> Option<Statement<'a>> {
        let span = call.span;
        let mut parts = arguments(call).into_iter();
        let (object, step) = (parts.next()?, parts.next()?);
        let mut step = into_arrow(step)?;
        let pattern = self.param(&mut step)?;
        let declarations = self.declared(pattern, None);
        let left = ForStatementLeft::new_variable_declaration(
            SPAN,
            VariableDeclarationKind::Const,
            declarations,
            false,
            self.cx,
        );
        let body = self.step(step, sentinels)?;
        if kind == Kind::EachIn {
            return Some(Statement::new_for_in_statement(
                span, left, object, body, self.cx,
            ));
        }
        if iterable_literal(&object) {
            return Some(Statement::new_for_of_statement(
                span, false, left, object, body, self.cx,
            ));
        }
        if kind == Kind::EachOfHeld && !suspends(&object) {
            let read = self.applied(object);
            return Some(Statement::new_for_of_statement(
                span, false, left, read, body, self.cx,
            ));
        }
        Some(self.held(span, object, (left, kind), body))
    }

    fn applied(&self, read: Expression<'a>) -> Expression<'a> {
        let params = FormalParameters::boxed(
            SPAN,
            FormalParameterKind::ArrowFormalParameters,
            AVec::new_in(self.cx),
            None,
            self.cx,
        );
        let arrow = Expression::new_arrow_function_expression(
            SPAN,
            false,
            None,
            params,
            None,
            ArrowFunctionBody::from(read),
            self.cx,
        );
        let no_arguments: AVec<'a, Argument<'a>> = AVec::new_in(self.cx);
        Expression::new_call_expression(SPAN, arrow, None, no_arguments, false, self.cx)
    }

    fn held(
        &self,
        span: Span,
        object: Expression<'a>,
        (left, kind): (ForStatementLeft<'a>, Kind),
        body: Statement<'a>,
    ) -> Statement<'a> {
        let pattern = BindingPattern::new_binding_identifier(SPAN, ITERATED, self.cx);
        let holder = Statement::new_variable_declaration(
            SPAN,
            VariableDeclarationKind::Const,
            self.declared(pattern, Some(object)),
            false,
            self.cx,
        );
        let read = match kind {
            Kind::EachOfHeld => self.applied(Expression::new_identifier(SPAN, ITERATED, self.cx)),
            _ => Expression::new_identifier(SPAN, ITERATED, self.cx),
        };
        let looped = Statement::new_for_of_statement(span, false, left, read, body, self.cx);
        self.block(vec![holder, looped])
    }

    fn looped(&self, call: CallExpression<'a>, sentinels: Sentinels) -> Option<Statement<'a>> {
        let span = call.span;
        let mut parts = arguments(call).into_iter();
        let (cond, step, first) = (parts.next()?, parts.next()?, parts.next()?);
        let Expression::BooleanLiteral(first) = stripped(first) else {
            return None;
        };
        let test = expression_of(into_arrow(cond)?)?;
        let body = self.step(into_arrow(step)?, sentinels)?;
        Some(match first.value {
            true => Statement::new_do_while_statement(span, body, test, self.cx),
            false => Statement::new_while_statement(span, test, body, self.cx),
        })
    }

    fn counted(&self, call: CallExpression<'a>, sentinels: Sentinels) -> Option<Statement<'a>> {
        let span = call.span;
        let mut parts = arguments(call).into_iter();
        let (init, test, next, step) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        let mut step = into_arrow(step)?;
        let pattern = self.param(&mut step)?;
        let BindingPattern::BindingIdentifier(id) = &pattern else {
            return None;
        };
        let name = id.name;
        let test = expression_of(into_arrow(test)?)?;
        let next = expression_of(into_arrow(next)?)?;
        let target = AssignmentTarget::new_assignment_target_identifier(SPAN, name, self.cx);
        let update = Expression::new_assignment_expression(
            SPAN,
            AssignmentOperator::Assign,
            target,
            next,
            self.cx,
        );
        let declarations = self.declared(pattern, Some(init));
        let init = ForStatementInit::new_variable_declaration(
            SPAN,
            VariableDeclarationKind::Let,
            declarations,
            false,
            self.cx,
        );
        let body = self.step(step, sentinels)?;
        Some(Statement::new_for_statement(
            span,
            Some(init),
            Some(test),
            Some(update),
            body,
            self.cx,
        ))
    }

    fn recursion(&self, call: CallExpression<'a>, sentinels: Sentinels) -> Option<Statement<'a>> {
        let span = call.span;
        let applied = arguments(call).into_iter().next()?;
        let Expression::CallExpression(applied) = stripped(applied) else {
            return None;
        };
        let looping = into_arrow(arguments(applied.unbox()).into_iter().next()?)?;
        let Expression::ConditionalExpression(step) = stripped(expression_of(looping)?) else {
            return None;
        };
        let step = step.unbox();
        let Expression::CallExpression(dispatched) = stripped(step.consequent) else {
            return None;
        };
        let mut dispatched = dispatched.unbox();
        let dispatcher = into_arrow(dispatched.callee.take_in(self.cx))?;
        let body = arguments(dispatched).into_iter().next()?;
        let Expression::ConditionalExpression(outer) = stripped(expression_of(dispatcher)?) else {
            return None;
        };
        let Expression::ConditionalExpression(inner) = stripped(outer.unbox().alternate) else {
            return None;
        };
        let mut update = into_body(into_arrow(inner.unbox().alternate)?);
        update.pop();
        let updates: Vec<Expression<'a>> = update
            .into_iter()
            .filter_map(|statement| match statement {
                Statement::ExpressionStatement(statement) => Some(statement.unbox().expression),
                _ => None,
            })
            .collect();
        let update = match updates.len() {
            0 => None,
            1 => updates.into_iter().next(),
            _ => Some(Expression::new_sequence_expression(
                SPAN,
                AVec::from_iter_in(updates, self.cx),
                self.cx,
            )),
        };
        let mut statements = Vec::new();
        self.settled(sentinels, body, &mut statements);
        let body = self.block(statements);
        Some(Statement::new_for_statement(
            span,
            None,
            Some(step.test),
            update,
            body,
            self.cx,
        ))
    }

    fn built(
        &self,
        call: CallExpression<'a>,
        kind: Kind,
        sentinels: Sentinels,
    ) -> Option<Statement<'a>> {
        match kind {
            Kind::EachOf | Kind::EachOfHeld | Kind::EachIn => self.each(call, kind, sentinels),
            Kind::While => self.looped(call, sentinels),
            Kind::For => self.counted(call, sentinels),
            Kind::Trampoline => self.recursion(call, sentinels),
        }
    }
}

impl<'a> Rewrite<'_, 'a, '_> {
    fn statements(&mut self, it: &mut AVec<'a, Statement<'a>>) {
        let returning = it.iter().any(|statement| {
            returned_call(statement).is_some_and(|call| self.sites.contains_key(&call.span))
        });
        for statement in it.iter_mut() {
            let Some(site) = call_of(statement).and_then(|call| self.sites.remove(&call.span))
            else {
                continue;
            };
            let Some(call) = into_call(statement.take_in(self.cx)) else {
                continue;
            };
            if let Some(built) = self.built(call, site.kind, site.sentinels) {
                *statement = built;
                self.changes += 1;
            }
        }
        if returning {
            self.returning(it);
        }
    }

    fn returning(&mut self, it: &mut AVec<'a, Statement<'a>>) {
        let taken = it.take_in(self.cx);
        let mut skip_next = false;
        for statement in taken {
            if std::mem::take(&mut skip_next) {
                continue;
            }
            let site = returned_call(&statement).and_then(|call| self.sites.remove(&call.span));
            let Some(site) = site else {
                it.push(statement);
                continue;
            };
            let Some(call) = into_returned_call(statement) else {
                continue;
            };
            if let Some(built) = self.built(call, site.kind, site.sentinels) {
                it.push(built);
                skip_next = true;
                self.changes += 1;
            }
        }
    }

    pub(super) fn run(mut self, program: &mut Program<'a>) -> usize {
        let mut statements = |it: &mut AVec<'a, Statement<'a>>| self.statements(it);
        HooksMut {
            statements: Some(&mut statements),
            ..HooksMut::default()
        }
        .visit_program(program);
        self.changes
    }
}
