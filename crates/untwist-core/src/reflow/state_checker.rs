use std::borrow::Cow;

use oxc_ast::ast::*;
use oxc_syntax::operator::AssignmentOperator;

use crate::ast_util::prop::member_parts;
use crate::guard_shape::{state_checker, Stored};
use crate::visit_js::{walk_js, VisitJs};

const PROTOTYPE: &str = "prototype";

pub(super) struct CheckerRun<'k> {
    pub(super) checker: &'k str,
    pub(super) method: Cow<'k, str>,
    pub(super) decoder: &'k str,
}

pub(super) fn state_word<'k, 'a>(
    before: &'k [Statement<'a>],
    run: &CheckerRun<'_>,
) -> Option<(usize, &'k Function<'a>)> {
    let (index, constructor, methods, stored) = checked_state(before, run)?;
    let only_called = !mentions_besides_storing(constructor, stored.param)
        && only_calls_the_slot(&methods, stored.slot);
    only_called.then_some((index, stored.word))
}

type Checked<'k, 'a> = (usize, &'k Function<'a>, Vec<Method<'k, 'a>>, Stored<'k, 'a>);

fn checked_state<'k, 'a>(
    before: &'k [Statement<'a>],
    run: &CheckerRun<'_>,
) -> Option<Checked<'k, 'a>> {
    let (index, constructor) = before
        .iter()
        .enumerate()
        .find_map(|(index, statement)| Some((index, declared_function(statement, run.checker)?)))?;
    let methods: Vec<_> = before[index + 1..]
        .iter()
        .map(|statement| method_of(statement, run.checker))
        .collect::<Option<_>>()?;
    let (_, check) = only_method(&methods, &run.method)?;
    let stored = state_checker(constructor, check, run.decoder)?;
    Some((index, constructor, methods, stored))
}

fn only_method<'m, 'k, 'a>(methods: &'m [Method<'k, 'a>], key: &str) -> Option<&'m Method<'k, 'a>> {
    let mut named = methods.iter().filter(|(name, _)| name == key);
    named.next().filter(|_| named.next().is_none())
}

fn declared_function<'k, 'a>(statement: &'k Statement<'a>, name: &str) -> Option<&'k Function<'a>> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    declaration.declarations.iter().find_map(|declarator| {
        match (&declarator.id, &declarator.init) {
            (
                BindingPattern::BindingIdentifier(id),
                Some(Expression::FunctionExpression(function)),
            ) if id.name == name => Some(&**function),
            _ => None,
        }
    })
}

type Method<'k, 'a> = (Cow<'k, str>, &'k Function<'a>);

fn method_of<'k, 'a>(statement: &'k Statement<'a>, checker: &str) -> Option<Method<'k, 'a>> {
    let Statement::ExpressionStatement(only) = statement else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = &only.expression else {
        return None;
    };
    let Expression::FunctionExpression(function) = &assign.right else {
        return None;
    };
    let member = assign.left.as_member_expression()?;
    let (holder, holder_key) = member_parts(member.object())?;
    let owned = holder_key == PROTOTYPE
        && assign.operator == AssignmentOperator::Assign
        && matches!(holder, Expression::Identifier(id) if id.name == checker);
    owned.then_some((
        Cow::Borrowed(member.static_property_name()?.as_str()?),
        function,
    ))
}

fn mentions_besides_storing(checker: &Function<'_>, stored: &str) -> bool {
    let mut reads = Reads::of_value(stored);
    if let Some(body) = &checker.body {
        reads.visit_function_body(body);
    }
    reads.loose != 1
}

fn only_calls_the_slot(methods: &[Method<'_, '_>], slot: &str) -> bool {
    let mut reads = Reads {
        slot: Some(slot),
        ..Reads::of_value("")
    };
    for body in methods
        .iter()
        .filter_map(|(_, method)| method.body.as_ref())
    {
        reads.visit_function_body(body);
    }
    reads.loose == 0
        && reads.passed_to.iter().all(|key| {
            only_method(methods, key).is_some_and(|(_, method)| only_calls_its_argument(method))
        })
}

fn only_calls_its_argument(method: &Function<'_>) -> bool {
    let [only] = method.params.items.as_slice() else {
        return false;
    };
    let (BindingPattern::BindingIdentifier(value), Some(body)) = (&only.pattern, &method.body)
    else {
        return false;
    };
    let mut reads = Reads::of_value(value.name.as_str());
    reads.visit_function_body(body);
    reads.loose == 0
}

fn counts_with(looped: &ForStatement<'_>, name: &str) -> bool {
    let Some(ForStatementInit::VariableDeclaration(counters)) = &looped.init else {
        return false;
    };
    counters.kind == VariableDeclarationKind::Let
        && counters.declarations.iter().any(
            |counter| matches!(&counter.id, BindingPattern::BindingIdentifier(id) if id.name == name),
        )
}

struct Reads<'n> {
    value: &'n str,
    slot: Option<&'n str>,
    passed_to: Vec<String>,
    loose: usize,
}

impl<'n> Reads<'n> {
    fn of_value(value: &'n str) -> Self {
        Reads {
            value,
            slot: None,
            passed_to: Vec::new(),
            loose: 0,
        }
    }

    fn receiver_of_the_slot(&self, call: &CallExpression<'_>) -> Option<String> {
        let (receiver, key) = member_parts(&call.callee)?;
        let [only] = call.arguments.as_slice() else {
            return None;
        };
        let (holder, slot) = member_parts(only.as_expression()?)?;
        let passes = matches!(receiver, Expression::ThisExpression(_))
            && matches!(holder, Expression::ThisExpression(_))
            && Some(slot.as_ref()) == self.slot;
        passes.then(|| key.into_owned())
    }
}

impl<'a> VisitJs<'a> for Reads<'_> {
    crate::hooks!(
        visit_expression,
        visit_call_expression,
        visit_identifier_reference,
        visit_this_expression,
        visit_for_statement
    );

    fn visit_expression(&mut self, it: &Expression<'a>) {
        let known = member_parts(it).filter(|(holder, _)| {
            self.slot.is_some() && matches!(holder, Expression::ThisExpression(_))
        });
        match known {
            Some((_, key)) => self.loose += usize::from(Some(key.as_ref()) == self.slot),
            None => walk_js::walk_expression(self, it),
        }
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if let Some(receiver) = self.receiver_of_the_slot(it) {
            self.passed_to.push(receiver);
            return;
        }
        if matches!(&it.callee, Expression::Identifier(id) if id.name == self.value) {
            for argument in &it.arguments {
                self.visit_argument(argument);
            }
            return;
        }
        walk_js::walk_call_expression(self, it);
    }

    fn visit_for_statement(&mut self, it: &ForStatement<'a>) {
        let outer = self.value;
        if counts_with(it, outer) {
            self.value = "";
        }
        walk_js::walk_for_statement(self, it);
        self.value = outer;
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.loose += usize::from(it.name == self.value);
    }

    fn visit_this_expression(&mut self, _: &ThisExpression) {
        self.loose += usize::from(self.slot.is_some());
    }
}
