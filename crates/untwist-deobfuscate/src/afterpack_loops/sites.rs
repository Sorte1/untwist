use std::cell::Cell;

use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;

use super::helpers::{Helper, Kind, Known, Sentinels, Value};
use super::settle::settles;
use crate::bindings::resolved_symbol;
use crate::hooked::Hooks;

pub(super) struct Site {
    pub(super) kind: Kind,
    pub(super) sentinels: Sentinels,
}

pub(super) fn boxed<'k, 'a>(expr: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
    match expr.without_parentheses() {
        Expression::ArrayExpression(array) => match array.elements.as_slice() {
            [only] => only.as_expression(),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn arrow<'k, 'a>(argument: &'k Argument<'a>) -> Option<&'k ArrowFunctionExpression<'a>> {
    match argument.as_expression()?.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow)
            if !arrow.r#async && arrow.params.rest.is_none() =>
        {
            Some(arrow)
        }
        _ => None,
    }
}

pub(super) fn param<'k>(
    arrow: &'k ArrowFunctionExpression<'_>,
) -> Option<&'k BindingIdentifier<'k>> {
    match arrow.params.items.as_slice() {
        [only] => match &only.pattern {
            BindingPattern::BindingIdentifier(id) if only.initializer.is_none() => Some(id),
            _ => None,
        },
        _ => None,
    }
}

fn read_only(symbol: SymbolId, scoping: &Scoping) -> bool {
    scoping
        .get_resolved_references(symbol)
        .all(|reference| reference.is_read() && !reference.is_write())
}

fn names(expr: &Expression<'_>, name: &str) -> bool {
    let mut found = false;
    let mut reference = |it: &IdentifierReference<'_>| found |= it.name.as_str() == name;
    Hooks {
        reference: Some(&mut reference),
        ..Hooks::default()
    }
    .visit_expression(expr);
    found
}

const CONTEXT_NAMES: [&str; 2] = ["yield", "await"];
const MAX_TAIL_DEPTH: u32 = 32;
pub(super) const ITERATED: &str = "o";

fn moves_unsafely(call: &CallExpression<'_>) -> bool {
    let found = Cell::new(false);
    let mut reference = |it: &IdentifierReference<'_>| {
        found.set(found.get() || CONTEXT_NAMES.contains(&it.name.as_str()))
    };
    let mut binding = |it: &BindingIdentifier<'_>| {
        found.set(found.get() || CONTEXT_NAMES.contains(&it.name.as_str()))
    };
    let mut statement = |it: &Statement<'_>| {
        found.set(found.get() || matches!(it, Statement::LabeledStatement(_)));
    };
    let mut hooks = Hooks {
        reference: Some(&mut reference),
        binding: Some(&mut binding),
        statement: Some(&mut statement),
        ..Hooks::default()
    };
    hooks.visit_arguments(&call.arguments);
    found.get()
}

fn makes_closures(expr: &Expression<'_>) -> bool {
    let found = Cell::new(false);
    let mut function = |_: &Function<'_>| {
        found.set(true);
        false
    };
    let mut arrow = |_: &ArrowFunctionExpression<'_>| {
        found.set(true);
        false
    };
    let mut class = |_: &Class<'_>| {
        found.set(true);
        false
    };
    Hooks {
        function: Some(&mut function),
        arrow: Some(&mut arrow),
        class: Some(&mut class),
        ..Hooks::default()
    }
    .visit_expression(expr);
    found.get()
}

pub(super) fn iterable_literal(expr: &Expression<'_>) -> bool {
    matches!(
        expr.without_parentheses(),
        Expression::ArrayExpression(_) | Expression::StringLiteral(_)
    )
}

fn returns_or_hoists(statements: &[Statement<'_>]) -> bool {
    let found = Cell::new(false);
    let mut ret = |_: &ReturnStatement<'_>| found.set(true);
    let mut declaration = |it: &VariableDeclaration<'_>| {
        found.set(found.get() || it.kind == VariableDeclarationKind::Var);
    };
    let mut function = |it: &Function<'_>| {
        found.set(found.get() || it.is_declaration());
        false
    };
    let mut arrow = |_: &ArrowFunctionExpression<'_>| false;
    let mut hooks = Hooks {
        ret: Some(&mut ret),
        declaration: Some(&mut declaration),
        function: Some(&mut function),
        arrow: Some(&mut arrow),
        ..Hooks::default()
    };
    for statement in statements {
        hooks.visit_statement(statement);
    }
    found.get()
}

pub(super) fn expression_body<'k, 'a>(
    arrow: &'k ArrowFunctionExpression<'a>,
) -> Option<&'k Expression<'a>> {
    arrow.get_expression()
}

fn step_settles(
    arrow: &ArrowFunctionExpression<'_>,
    sentinels: &Sentinels,
    scoping: &Scoping,
) -> bool {
    if let Some(value) = expression_body(arrow) {
        return settles(value, sentinels, scoping);
    }
    let Some(function) = arrow.get_function_body() else {
        return false;
    };
    function.directives.is_empty() && tail_settles(&function.statements, sentinels, scoping, 0)
}

fn branch_settles(
    statement: &Statement<'_>,
    sentinels: &Sentinels,
    scoping: &Scoping,
    depth: u32,
) -> bool {
    match statement {
        Statement::BlockStatement(block) => tail_settles(&block.body, sentinels, scoping, depth),
        other => tail_settles(std::slice::from_ref(other), sentinels, scoping, depth),
    }
}

fn tail_settles(
    statements: &[Statement<'_>],
    sentinels: &Sentinels,
    scoping: &Scoping,
    depth: u32,
) -> bool {
    let Some((last, before)) = statements.split_last() else {
        return false;
    };
    if depth > MAX_TAIL_DEPTH || returns_or_hoists(before) {
        return false;
    }
    match last {
        Statement::ReturnStatement(ret) => ret
            .argument
            .as_ref()
            .is_some_and(|v| settles(v, sentinels, scoping)),
        Statement::IfStatement(branch) => branch.alternate.as_ref().is_some_and(|alternate| {
            branch_settles(&branch.consequent, sentinels, scoping, depth + 1)
                && branch_settles(alternate, sentinels, scoping, depth + 1)
        }),
        _ => false,
    }
}

fn bound_step(arrow: &ArrowFunctionExpression<'_>, scoping: &Scoping) -> Option<String> {
    let id = param(arrow)?;
    let symbol = id.symbol_id.get()?;
    read_only(symbol, scoping).then(|| id.name.to_string())
}

fn each(call: &CallExpression<'_>, kind: Kind, sentinels: &Sentinels, scoping: &Scoping) -> bool {
    let [object, step] = call.arguments.as_slice() else {
        return false;
    };
    let (Some(object), Some(step)) = (object.as_expression(), arrow(step)) else {
        return false;
    };
    let Some(name) = bound_step(step, scoping) else {
        return false;
    };
    let held = kind == Kind::EachIn
        || iterable_literal(object)
        || (name != ITERATED
            && !names(object, ITERATED)
            && !call.arguments[1]
                .as_expression()
                .is_some_and(|step| names(step, ITERATED)));
    held && !names(object, &name) && step_settles(step, sentinels, scoping)
}

fn looped(call: &CallExpression<'_>, sentinels: &Sentinels, scoping: &Scoping) -> bool {
    let [cond, step, first] = call.arguments.as_slice() else {
        return false;
    };
    let (Some(cond), Some(step)) = (arrow(cond), arrow(step)) else {
        return false;
    };
    let first = matches!(
        first.as_expression().map(Expression::without_parentheses),
        Some(Expression::BooleanLiteral(_))
    );
    first
        && cond.params.items.is_empty()
        && step.params.items.is_empty()
        && expression_body(cond).is_some()
        && step_settles(step, sentinels, scoping)
}

fn counted(call: &CallExpression<'_>, sentinels: &Sentinels, scoping: &Scoping) -> bool {
    let [init, test, next, step] = call.arguments.as_slice() else {
        return false;
    };
    let (Some(init), Some(test), Some(next), Some(step)) =
        (init.as_expression(), arrow(test), arrow(next), arrow(step))
    else {
        return false;
    };
    let names_of: Option<Vec<String>> = [test, next, step]
        .iter()
        .map(|arrow| bound_step(arrow, scoping))
        .collect();
    let Some(names_of) = names_of else {
        return false;
    };
    let same = names_of.iter().all(|name| *name == names_of[0]);
    same && !names(init, &names_of[0])
        && expression_body(test).is_some()
        && expression_body(next).is_some_and(|next| !makes_closures(next))
        && step_settles(step, sentinels, scoping)
}

fn self_applied<'k, 'a>(
    expr: &'k Expression<'a>,
    scoping: &Scoping,
) -> Option<&'k ArrowFunctionExpression<'a>> {
    let Expression::CallExpression(call) = expr.without_parentheses() else {
        return None;
    };
    let [inner] = call.arguments.as_slice() else {
        return None;
    };
    let Expression::ArrowFunctionExpression(outer) = call.callee.without_parentheses() else {
        return None;
    };
    if call.optional || outer.r#async {
        return None;
    }
    let symbol = param(outer)?.symbol_id.get()?;
    let Expression::CallExpression(applied) = expression_body(outer)?.without_parentheses() else {
        return None;
    };
    let reads = |e: &Expression<'_>| symbol_of(e, scoping) == Some(symbol);
    let [argument] = applied.arguments.as_slice() else {
        return None;
    };
    let quiet = scoping.get_resolved_reference_ids(symbol).len() == 2;
    let ok = quiet
        && !applied.optional
        && reads(&applied.callee)
        && argument.as_expression().is_some_and(reads);
    ok.then(|| arrow(inner)).flatten()
}

fn recursion(
    call: &CallExpression<'_>,
    known: &Known,
    scoping: &Scoping,
    boxed: bool,
) -> Option<Sentinels> {
    let [only] = call.arguments.as_slice() else {
        return None;
    };
    let looping = self_applied(only.as_expression()?, scoping)?;
    let again = param(looping)?.symbol_id.get()?;
    let Expression::ConditionalExpression(step) = expression_body(looping)?.without_parentheses()
    else {
        return None;
    };
    let Expression::CallExpression(dispatched) = step.consequent.without_parentheses() else {
        return None;
    };
    let [body] = dispatched.arguments.as_slice() else {
        return None;
    };
    let dispatcher = match dispatched.callee.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow) if !arrow.r#async && !dispatched.optional => {
            arrow
        }
        _ => return None,
    };
    let (sentinels, thunk) = recursion_dispatch(dispatcher, known, scoping)?;
    let sentinels = Sentinels { boxed, ..sentinels };
    thunk_update(thunk, again, scoping)?;
    let undefined = matches!(step.alternate.without_parentheses(), Expression::Identifier(id) if resolved_symbol(id, scoping) == Some(sentinels.undefined));
    let body = body.as_expression()?;
    let quiet = scoping.get_resolved_reference_ids(again).len() == 2;
    (undefined && quiet && settles(body, &sentinels, scoping)).then_some(sentinels)
}

fn symbol_of(expr: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    match expr.without_parentheses() {
        Expression::Identifier(id) => resolved_symbol(id, scoping),
        _ => None,
    }
}

fn compared(
    expr: &Expression<'_>,
    operator: BinaryOperator,
    param: SymbolId,
    scoping: &Scoping,
) -> Option<SymbolId> {
    let Expression::BinaryExpression(binary) = expr.without_parentheses() else {
        return None;
    };
    (binary.operator == operator && symbol_of(&binary.left, scoping) == Some(param))
        .then(|| symbol_of(&binary.right, scoping))
        .flatten()
}

fn recursion_dispatch<'k, 'a>(
    dispatcher: &'k ArrowFunctionExpression<'a>,
    known: &Known,
    scoping: &Scoping,
) -> Option<(Sentinels, &'k ArrowFunctionExpression<'a>)> {
    let value = param(dispatcher)?.symbol_id.get()?;
    let Expression::ConditionalExpression(outer) =
        expression_body(dispatcher)?.without_parentheses()
    else {
        return None;
    };
    let stop = compared(&outer.test, BinaryOperator::StrictEquality, value, scoping)?;
    let undefined = symbol_of(&outer.consequent, scoping)?;
    let Expression::ConditionalExpression(inner) = outer.alternate.without_parentheses() else {
        return None;
    };
    let Expression::LogicalExpression(both) = inner.test.without_parentheses() else {
        return None;
    };
    if both.operator != LogicalOperator::And || symbol_of(&inner.consequent, scoping) != Some(value)
    {
        return None;
    }
    let first = compared(&both.left, BinaryOperator::StrictInequality, value, scoping)?;
    let skip = compared(
        &both.right,
        BinaryOperator::StrictInequality,
        value,
        scoping,
    )?;
    let thunk = match inner.alternate.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow)
            if !arrow.r#async && arrow.params.items.is_empty() =>
        {
            arrow
        }
        _ => return None,
    };
    let values = &known.values;
    let sound = first == undefined
        && values.get(&undefined) == Some(&Value::Undefined)
        && values.get(&skip) == Some(&Value::Fresh)
        && values.get(&stop) == Some(&Value::Fresh)
        && skip != stop
        && scoping.get_resolved_reference_ids(value).len() == 4;
    sound.then_some((
        Sentinels {
            undefined,
            skip,
            stop,
            boxed: false,
        },
        thunk,
    ))
}

fn thunk_update<'k, 'a>(
    thunk: &'k ArrowFunctionExpression<'a>,
    again: SymbolId,
    scoping: &Scoping,
) -> Option<&'k [Statement<'a>]> {
    let function = thunk.get_function_body()?;
    let (last, update) = function.statements.split_last()?;
    let Statement::ReturnStatement(ret) = last else {
        return None;
    };
    let Expression::CallExpression(call) = ret.argument.as_ref()?.without_parentheses() else {
        return None;
    };
    let reads = |e: &Expression<'_>| symbol_of(e, scoping) == Some(again);
    let [argument] = call.arguments.as_slice() else {
        return None;
    };
    let applied =
        !call.optional && reads(&call.callee) && argument.as_expression().is_some_and(reads);
    let plain = update
        .iter()
        .all(|s| matches!(s, Statement::ExpressionStatement(_)));
    (applied && plain && function.directives.is_empty()).then_some(update)
}

pub(super) fn helper_callee<'k, 'a>(
    call: &'k CallExpression<'a>,
) -> Option<&'k IdentifierReference<'a>> {
    match call.callee.without_parentheses() {
        Expression::Identifier(callee) => Some(callee),
        Expression::SequenceExpression(sequence) => match sequence.expressions.as_slice() {
            [Expression::NumericLiteral(zero), Expression::Identifier(callee)]
                if zero.value == 0.0 =>
            {
                Some(callee)
            }
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn site(
    call: &CallExpression<'_>,
    known: &Known,
    scoping: &Scoping,
    boxed: bool,
) -> Option<Site> {
    let callee = helper_callee(call)?;
    if call.optional || moves_unsafely(call) {
        return None;
    }
    let Helper { kind, sentinels } = *known.helpers.get(&resolved_symbol(callee, scoping)?)?;
    let sentinels = match (kind, sentinels) {
        (Kind::Trampoline, _) => recursion(call, known, scoping, boxed)?,
        (_, Some(sentinels)) => Sentinels { boxed, ..sentinels },
        _ => return None,
    };
    let fits = match kind {
        Kind::EachOf | Kind::EachOfHeld | Kind::EachIn => each(call, kind, &sentinels, scoping),
        Kind::While => looped(call, &sentinels, scoping),
        Kind::For => counted(call, &sentinels, scoping),
        Kind::Trampoline => true,
    };
    fits.then_some(Site { kind, sentinels })
}
