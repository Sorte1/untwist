use oxc_allocator::TakeIn;
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_semantic::Scoping;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use untwist_core::pass::Cx;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::agen_roles::Wrapper;
use super::chain::{callee_path, member_path, path_of, resolves_to};
use super::for_await;

const WRAPPER: &str = "AsyncGeneratorWrapper";
const RECORD: &str = "AsyncGeneratorWrapper$ActionRecord";
const AWAIT: &str = "AsyncGeneratorWrapper$ActionEnum.AWAIT_VALUE";
const YIELD: &str = "AsyncGeneratorWrapper$ActionEnum.YIELD_VALUE";
const DELEGATE: &str = "AsyncGeneratorWrapper$ActionEnum.YIELD_STAR";
const MAKE: &str = "makeAsyncIterator";
const YIELD_VALUE: f64 = 0.0;
const YIELD_STAR: f64 = 1.0;
const AWAIT_VALUE: f64 = 2.0;

#[derive(Clone, Copy)]
pub enum AsyncRuntime {
    Paths(SymbolId),
    Renamed(Wrapper),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Await,
    Yield,
    Delegate,
}

pub struct Paths<'s> {
    runtime: AsyncRuntime,
    scoping: &'s Scoping,
}

fn is_symbol(expression: &Expression<'_>, symbol: SymbolId, scoping: &Scoping) -> bool {
    matches!(expression.without_parentheses(), Expression::Identifier(id) if resolves_to(id, symbol, scoping))
}

impl<'s> Paths<'s> {
    pub fn new(runtime: AsyncRuntime, scoping: &'s Scoping) -> Self {
        Paths { runtime, scoping }
    }

    fn is(
        &self,
        expression: &Expression<'_>,
        path: &str,
        symbol: fn(&Wrapper) -> SymbolId,
    ) -> bool {
        match self.runtime {
            AsyncRuntime::Paths(root) => {
                path_of(expression, root, self.scoping).is_some_and(|found| found == path)
            }
            AsyncRuntime::Renamed(wrapper) => is_symbol(expression, symbol(&wrapper), self.scoping),
        }
    }

    pub fn is_make(&self, callee: &Expression<'_>) -> bool {
        match self.runtime {
            AsyncRuntime::Paths(root) => {
                callee_path(callee, root, self.scoping).is_some_and(|path| path == MAKE)
            }
            AsyncRuntime::Renamed(wrapper) => is_symbol(callee, wrapper.make, self.scoping),
        }
    }

    fn kind(&self, kind: &Argument<'_>) -> Option<Action> {
        match (self.runtime, kind) {
            (AsyncRuntime::Paths(root), Argument::StaticMemberExpression(kind)) => {
                match member_path(kind, root, self.scoping)?.as_str() {
                    AWAIT => Some(Action::Await),
                    YIELD => Some(Action::Yield),
                    DELEGATE => Some(Action::Delegate),
                    _ => None,
                }
            }
            (AsyncRuntime::Renamed(_), Argument::NumericLiteral(kind)) => {
                if kind.value == AWAIT_VALUE {
                    Some(Action::Await)
                } else if kind.value == YIELD_VALUE {
                    Some(Action::Yield)
                } else if kind.value == YIELD_STAR {
                    Some(Action::Delegate)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn action(&self, expression: &Expression<'_>) -> Option<Action> {
        let Expression::NewExpression(record) = expression.without_parentheses() else {
            return None;
        };
        if !self.is(&record.callee, RECORD, |wrapper| wrapper.record) {
            return None;
        }
        let [kind, value] = record.arguments.as_slice() else {
            return None;
        };
        value.as_expression()?;
        self.kind(kind)
    }
}

fn record_value<'k, 'a>(expression: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
    let Expression::NewExpression(record) = expression.without_parentheses() else {
        return None;
    };
    record.arguments.get(1)?.as_expression()
}

fn plain_key(property: &ObjectProperty<'_>) -> bool {
    let name = match &property.key {
        PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
        PropertyKey::StringLiteral(literal) => literal.value.as_str(),
        PropertyKey::NumericLiteral(_) => Some("0"),
        _ => None,
    };
    !property.computed && name.is_some_and(|name| name != "then" && name != "__proto__")
}

fn non_thenable(expression: &Expression<'_>) -> bool {
    match expression.without_parentheses() {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::TemplateLiteral(_)
        | Expression::UnaryExpression(_)
        | Expression::BinaryExpression(_)
        | Expression::UpdateExpression(_) => true,
        Expression::LogicalExpression(logical) => {
            non_thenable(&logical.left) && non_thenable(&logical.right)
        }
        Expression::ConditionalExpression(conditional) => {
            non_thenable(&conditional.consequent) && non_thenable(&conditional.alternate)
        }
        Expression::ArrayExpression(_) => true,
        Expression::ObjectExpression(object) => object.properties.iter().all(|property| {
            matches!(property, ObjectPropertyKind::ObjectProperty(property) if plain_key(property))
        }),
        _ => false,
    }
}

struct Checks<'p, 's> {
    paths: &'p Paths<'s>,
    own_name: Option<String>,
    depth: u32,
    bad: bool,
}

impl<'a> VisitJs<'a> for Checks<'_, '_> {
    untwist_core::hooks!(
        visit_function,
        visit_yield_expression,
        visit_return_statement,
        visit_this_expression,
        visit_identifier_reference,
        visit_binding_identifier,
        visit_new_target,
        visit_super,
    );

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.depth += 1;
        walk_js::walk_function(self, it, flags);
        self.depth -= 1;
    }

    fn visit_yield_expression(&mut self, it: &YieldExpression<'a>) {
        if self.depth == 0 {
            let action = it
                .argument
                .as_ref()
                .and_then(|value| self.paths.action(value));
            let settled = action != Some(Action::Yield)
                || it
                    .argument
                    .as_ref()
                    .and_then(record_value)
                    .is_some_and(non_thenable);
            self.bad |= it.delegate || action.is_none() || !settled;
        }
        walk_js::walk_yield_expression(self, it);
    }

    fn visit_return_statement(&mut self, it: &ReturnStatement<'a>) {
        if self.depth == 0 {
            self.bad |= it
                .argument
                .as_ref()
                .is_some_and(|value| !self.settled_return(value));
        }
        walk_js::walk_return_statement(self, it);
    }

    fn visit_this_expression(&mut self, _it: &ThisExpression) {
        self.bad |= self.depth == 0;
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let name = it.name.as_str();
        self.bad |= name == "await"
            || (self.depth == 0 && name == "arguments")
            || self.own_name.as_deref() == Some(name);
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.bad |= it.name.as_str() == "await";
    }

    fn visit_new_target(&mut self, _it: &NewTarget) {
        self.bad |= self.depth == 0;
    }

    fn visit_super(&mut self, _it: &Super) {
        self.bad = true;
    }
}

impl Checks<'_, '_> {
    fn settled_return(&self, value: &Expression<'_>) -> bool {
        if self.paths.action(value) == Some(Action::Yield) {
            return record_value(value).is_some_and(non_thenable);
        }
        non_thenable(value)
    }
}

struct Actions<'p, 's, 'c, 'a, 'x> {
    paths: &'p Paths<'s>,
    cx: &'c Cx<'a, 'x>,
}

impl<'a> VisitMut<'a> for Actions<'_, '_, '_, 'a, '_> {
    fn visit_function(&mut self, _it: &mut Function<'a>, _flags: ScopeFlags) {}

    fn visit_return_statement(&mut self, it: &mut ReturnStatement<'a>) {
        walk_mut::walk_return_statement(self, it);
        let returned = it
            .argument
            .as_ref()
            .and_then(|value| self.paths.action(value));
        if returned != Some(Action::Yield) {
            return;
        }
        let Some(Expression::NewExpression(mut record)) = it.argument.take() else {
            return;
        };
        it.argument = record
            .arguments
            .pop()
            .and_then(|value| Expression::try_from(value).ok());
    }

    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        walk_mut::walk_expression(self, it);
        let Expression::YieldExpression(found) = it else {
            return;
        };
        let span = found.span;
        let Some(action) = found
            .argument
            .as_ref()
            .and_then(|value| self.paths.action(value))
        else {
            return;
        };
        let Some(Expression::NewExpression(mut record)) = found.argument.take() else {
            return;
        };
        let Some(value) = record
            .arguments
            .pop()
            .and_then(|value| Expression::try_from(value).ok())
        else {
            return;
        };
        *it = match action {
            Action::Await => Expression::new_await_expression(span, value, self.cx),
            Action::Yield => Expression::new_yield_expression(span, false, Some(value), self.cx),
            Action::Delegate => Expression::new_yield_expression(span, true, Some(value), self.cx),
        };
    }
}

fn wrapped<'k, 'a>(
    function: &'k Function<'a>,
    paths: &Paths<'_>,
) -> Option<(&'k Function<'a>, bool)> {
    if function.generator || function.r#async {
        return None;
    }
    let body = function.body.as_ref()?;
    let (Statement::ReturnStatement(ret), prefix) = body.statements.split_last()? else {
        return None;
    };
    let Expression::NewExpression(wrapper) = ret.argument.as_ref()?.without_parentheses() else {
        return None;
    };
    let [Argument::CallExpression(call)] = wrapper.arguments.as_slice() else {
        return None;
    };
    if !paths.is(&wrapper.callee, WRAPPER, |wrapper| wrapper.wrapper)
        || call.optional
        || !call.arguments.is_empty()
    {
        return None;
    }
    let Expression::FunctionExpression(inner) = call.callee.without_parentheses() else {
        return None;
    };
    let plain = inner.generator
        && !inner.r#async
        && inner.params.items.is_empty()
        && inner.params.rest.is_none()
        && inner
            .body
            .as_ref()
            .is_some_and(|body| body.directives.is_empty())
        && body.directives.is_empty();
    plain.then_some((inner, !prefix.is_empty()))
}

fn checked(inner: &Function<'_>, paths: &Paths<'_>) -> bool {
    let mut checks = Checks {
        paths,
        own_name: inner.id.as_ref().map(|id| id.name.as_str().to_string()),
        depth: 0,
        bad: false,
    };
    if let Some(body) = inner.body.as_ref() {
        checks.visit_function_body(body);
    }
    !checks.bad
}

fn wrapper_mut<'k, 'a>(function: &'k mut Function<'a>) -> Option<&'k mut Expression<'a>> {
    let body = function.body.as_mut()?;
    let Some(Statement::ReturnStatement(ret)) = body.statements.last_mut() else {
        return None;
    };
    let argument = ret.argument.as_mut()?;
    matches!(argument, Expression::NewExpression(_)).then_some(argument)
}

fn call_mut<'k, 'a>(wrapper: &'k mut Expression<'a>) -> Option<&'k mut Function<'a>> {
    let Expression::NewExpression(wrapper) = wrapper else {
        return None;
    };
    let Some(Argument::CallExpression(call)) = wrapper.arguments.first_mut() else {
        return None;
    };
    match &mut call.callee {
        Expression::FunctionExpression(inner) => Some(inner),
        Expression::ParenthesizedExpression(parens) => match &mut parens.expression {
            Expression::FunctionExpression(inner) => Some(inner),
            _ => None,
        },
        _ => None,
    }
}

pub fn rewrite<'a>(
    function: &mut Function<'a>,
    runtime: AsyncRuntime,
    cx: &Cx<'a, '_>,
) -> Option<()> {
    let paths = Paths::new(runtime, cx.scoping());
    let (inner, prefixed) = wrapped(function, &paths)?;
    checked(inner, &paths).then_some(())?;
    let wrapper = wrapper_mut(function)?;
    let inner = call_mut(wrapper)?;
    let mut actions = Actions { paths: &paths, cx };
    for statement in inner.body.as_mut()?.statements.iter_mut() {
        actions.visit_statement(statement);
    }
    if prefixed {
        inner.r#async = true;
        for_await::rewrite(inner, runtime, cx);
        let Expression::NewExpression(mut made) = wrapper.take_in(cx) else {
            return None;
        };
        *wrapper = Expression::try_from(made.arguments.pop()?).ok()?;
        return Some(());
    }
    let statements = inner.body.as_mut()?.statements.take_in(cx);
    let body = function.body.as_mut()?;
    body.statements = statements;
    function.generator = true;
    function.r#async = true;
    Some(())
}
