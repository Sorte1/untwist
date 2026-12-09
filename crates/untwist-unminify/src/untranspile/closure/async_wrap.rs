use oxc_allocator::TakeIn;
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_semantic::Scoping;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use untwist_core::pass::Cx;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::chain::{member_path, path_of};

const WRAPPER: &str = "AsyncGeneratorWrapper";
const RECORD: &str = "AsyncGeneratorWrapper$ActionRecord";
const AWAIT: &str = "AsyncGeneratorWrapper$ActionEnum.AWAIT_VALUE";
const YIELD: &str = "AsyncGeneratorWrapper$ActionEnum.YIELD_VALUE";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Await,
    Yield,
}

struct Paths<'s> {
    root: SymbolId,
    scoping: &'s Scoping,
}

impl Paths<'_> {
    fn is(&self, expression: &Expression<'_>, path: &str) -> bool {
        path_of(expression, self.root, self.scoping).is_some_and(|found| found == path)
    }

    fn action(&self, expression: &Expression<'_>) -> Option<Action> {
        let Expression::NewExpression(record) = expression.without_parentheses() else {
            return None;
        };
        if !self.is(&record.callee, RECORD) {
            return None;
        }
        let [Argument::StaticMemberExpression(kind), value] = record.arguments.as_slice() else {
            return None;
        };
        value.as_expression()?;
        match member_path(kind, self.root, self.scoping)?.as_str() {
            AWAIT => Some(Action::Await),
            YIELD => Some(Action::Yield),
            _ => None,
        }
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
            self.bad |= it.delegate || action.is_none();
        }
        walk_js::walk_yield_expression(self, it);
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

struct Actions<'p, 's, 'c, 'a, 'x> {
    paths: &'p Paths<'s>,
    cx: &'c Cx<'a, 'x>,
}

impl<'a> VisitMut<'a> for Actions<'_, '_, '_, 'a, '_> {
    fn visit_function(&mut self, _it: &mut Function<'a>, _flags: ScopeFlags) {}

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
        };
    }
}

fn wrapped<'k, 'a>(function: &'k Function<'a>, paths: &Paths<'_>) -> Option<&'k Function<'a>> {
    if function.generator || function.r#async {
        return None;
    }
    let body = function.body.as_ref()?;
    let [Statement::ReturnStatement(ret)] = body.statements.as_slice() else {
        return None;
    };
    let Expression::NewExpression(wrapper) = ret.argument.as_ref()?.without_parentheses() else {
        return None;
    };
    let [Argument::CallExpression(call)] = wrapper.arguments.as_slice() else {
        return None;
    };
    if !paths.is(&wrapper.callee, WRAPPER) || call.optional || !call.arguments.is_empty() {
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
    plain.then_some(inner)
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

fn inner_mut<'k, 'a>(function: &'k mut Function<'a>) -> Option<&'k mut Function<'a>> {
    let body = function.body.as_mut()?;
    let Some(Statement::ReturnStatement(ret)) = body.statements.first_mut() else {
        return None;
    };
    let Some(Expression::NewExpression(wrapper)) = ret.argument.as_mut() else {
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

pub fn rewrite<'a>(function: &mut Function<'a>, root: SymbolId, cx: &Cx<'a, '_>) -> Option<()> {
    let paths = Paths {
        root,
        scoping: cx.scoping(),
    };
    let inner = wrapped(function, &paths)?;
    checked(inner, &paths).then_some(())?;
    let inner = inner_mut(function)?;
    let mut statements = inner.body.as_mut()?.statements.take_in(cx);
    let mut actions = Actions { paths: &paths, cx };
    for statement in statements.iter_mut() {
        actions.visit_statement(statement);
    }
    let body = function.body.as_mut()?;
    body.statements = statements;
    function.generator = true;
    function.r#async = true;
    Some(())
}
