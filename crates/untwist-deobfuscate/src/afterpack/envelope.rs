use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::operator::{BinaryOperator, LogicalOperator, UnaryOperator};
use oxc_syntax::symbol::SymbolId;

use crate::bindings::resolved_symbol;
use crate::pure_calls::simple_params;

const GLOBAL: &str = "globalThis";
const GLOBAL_VALUES: [&str; 3] = ["Infinity", "NaN", "undefined"];
const MAX_DEPTH: u32 = 64;
const MAX_WRAPPERS: usize = 4;

pub(super) struct Envelope<'k, 'a> {
    pub(super) statement: usize,
    pub(super) wrappers: usize,
    pub(super) kept: usize,
    pub(super) outer: &'k CallExpression<'a>,
    pub(super) outer_params: Vec<SymbolId>,
    pub(super) decoders: Option<&'k CallExpression<'a>>,
    pub(super) decoder_params: Vec<SymbolId>,
    pub(super) layers: usize,
    pub(super) global: &'k CallExpression<'a>,
    pub(super) global_param: SymbolId,
}

fn sole_call<'k, 'a>(body: &'k ArrowFunctionBody<'a>) -> Option<&'k CallExpression<'a>> {
    let ArrowFunctionBody::FunctionBody(body) = body else {
        return None;
    };
    if !body.directives.is_empty() {
        return None;
    }
    let [Statement::ExpressionStatement(statement)] = body.statements.as_slice() else {
        return None;
    };
    selected(&statement.expression)
}

pub(super) fn literal_truth(test: &Expression<'_>) -> Option<bool> {
    truth(test, 0)
}

fn truth(test: &Expression<'_>, depth: u32) -> Option<bool> {
    if depth >= MAX_DEPTH {
        return None;
    }
    match test.without_parentheses() {
        Expression::BooleanLiteral(literal) => Some(literal.value),
        Expression::NumericLiteral(literal) => {
            Some(literal.value != 0.0 && !literal.value.is_nan())
        }
        Expression::LogicalExpression(logical) => short_circuit(logical, depth + 1),
        _ => None,
    }
}

fn short_circuit(logical: &LogicalExpression<'_>, depth: u32) -> Option<bool> {
    match (logical.operator, truth(&logical.left, depth)?) {
        (LogicalOperator::And, false) => Some(false),
        (LogicalOperator::Or, true) => Some(true),
        _ => None,
    }
}

fn literal(expr: &Expression<'_>) -> bool {
    literal_truth(expr).is_some()
}

#[derive(Clone, Copy)]
pub(super) enum Pick {
    Consequent,
    Alternate,
    Right,
    Last,
    Element,
}

pub(super) fn pick(inner: &Expression<'_>, depth: u32) -> Option<Pick> {
    match inner {
        Expression::ConditionalExpression(conditional) => {
            Some(match literal_truth(&conditional.test)? {
                true => Pick::Consequent,
                false => Pick::Alternate,
            })
        }
        Expression::LogicalExpression(logical) => {
            match (logical.operator, literal_truth(&logical.left)?) {
                (LogicalOperator::Or, false) | (LogicalOperator::And, true) => Some(Pick::Right),
                _ => None,
            }
        }
        Expression::SequenceExpression(sequence) => {
            let (_, before) = sequence.expressions.split_last()?;
            before.iter().all(literal).then_some(Pick::Last)
        }
        Expression::ComputedMemberExpression(member) => sole_element(member, depth)
            .is_some()
            .then_some(Pick::Element),
        _ => None,
    }
}

fn first_index(member: &ComputedMemberExpression<'_>) -> bool {
    !member.optional
        && matches!(member.expression.without_parentheses(),
            Expression::NumericLiteral(index) if index.value == 0.0)
}

fn sole_element<'k, 'a>(
    member: &'k ComputedMemberExpression<'a>,
    depth: u32,
) -> Option<&'k Expression<'a>> {
    if !first_index(member) {
        return None;
    }
    let Expression::ArrayExpression(array) = chosen(&member.object, depth + 1) else {
        return None;
    };
    match array.elements.as_slice() {
        [element] => element.as_expression(),
        _ => None,
    }
}

fn picked<'k, 'a>(inner: &'k Expression<'a>, pick: Pick, depth: u32) -> Option<&'k Expression<'a>> {
    match (inner, pick) {
        (Expression::ConditionalExpression(conditional), Pick::Consequent) => {
            Some(&conditional.consequent)
        }
        (Expression::ConditionalExpression(conditional), Pick::Alternate) => {
            Some(&conditional.alternate)
        }
        (Expression::LogicalExpression(logical), Pick::Right) => Some(&logical.right),
        (Expression::SequenceExpression(sequence), Pick::Last) => sequence.expressions.last(),
        (Expression::ComputedMemberExpression(member), Pick::Element) => {
            sole_element(member, depth)
        }
        _ => None,
    }
}

pub(super) fn chosen<'k, 'a>(expr: &'k Expression<'a>, depth: u32) -> &'k Expression<'a> {
    let inner = expr.without_parentheses();
    if depth >= MAX_DEPTH {
        return inner;
    }
    let next = pick(inner, depth).and_then(|pick| picked(inner, pick, depth));
    next.map_or(inner, |next| chosen(next, depth + 1))
}

fn selected_arrow<'k, 'a>(expr: &'k Expression<'a>) -> Option<&'k ArrowFunctionExpression<'a>> {
    match chosen(expr, 0) {
        Expression::ArrowFunctionExpression(arrow) => Some(arrow),
        _ => None,
    }
}

fn selected<'k, 'a>(expr: &'k Expression<'a>) -> Option<&'k CallExpression<'a>> {
    match chosen(expr, 0) {
        Expression::CallExpression(call) => Some(call),
        _ => None,
    }
}

fn arrow_callee<'k, 'a>(
    call: &'k CallExpression<'a>,
) -> Option<(&'k ArrowFunctionExpression<'a>, Vec<SymbolId>)> {
    let arrow = selected_arrow(&call.callee)?;
    if arrow.r#async || call.optional {
        return None;
    }
    let params = simple_params(&arrow.params)?;
    (params.len() == call.arguments.len()).then_some((arrow, params))
}

fn bare_declaration(statement: &Statement<'_>) -> bool {
    let Statement::VariableDeclaration(declaration) = statement else {
        return false;
    };
    declaration.kind != VariableDeclarationKind::Const
        && declaration.declarations.iter().all(|declarator| {
            declarator.init.is_none()
                && matches!(declarator.id, BindingPattern::BindingIdentifier(_))
        })
}

fn unbound_global(expr: &Expression<'_>, scoping: &Scoping, names: &[&str]) -> bool {
    matches!(expr.without_parentheses(), Expression::Identifier(id)
        if names.contains(&id.name.as_str()) && resolved_symbol(id, scoping).is_none())
}

pub(super) fn fresh_object(expr: &Expression<'_>) -> bool {
    matches!(
        chosen(expr, 0),
        Expression::ObjectExpression(_) | Expression::ArrayExpression(_)
    )
}

pub(super) fn coercion_text(expr: &Expression<'_>, scoping: &Scoping, depth: u32) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    let next = depth + 1;
    let value = chosen(expr, 0);
    match value {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_) => true,
        Expression::Identifier(_) => unbound_global(value, scoping, &GLOBAL_VALUES),
        Expression::ObjectExpression(object) => object.properties.is_empty(),
        Expression::ArrayExpression(array) => array.elements.is_empty(),
        Expression::UnaryExpression(unary) => {
            unary.operator == UnaryOperator::LogicalNot
                && matches!(
                    unary.argument.without_parentheses(),
                    Expression::NumericLiteral(_)
                )
        }
        Expression::BinaryExpression(binary) => match binary.operator {
            BinaryOperator::Division => {
                matches!(
                    binary.left.without_parentheses(),
                    Expression::NumericLiteral(_)
                ) && matches!(
                    binary.right.without_parentheses(),
                    Expression::NumericLiteral(_)
                )
            }
            BinaryOperator::Addition => {
                coercion_text(&binary.left, scoping, next)
                    && coercion_text(&binary.right, scoping, next)
            }
            _ => false,
        },
        Expression::ComputedMemberExpression(member) => {
            !member.optional
                && coercion_text(&member.object, scoping, next)
                && coercion_text(&member.expression, scoping, next)
        }
        _ => false,
    }
}

fn global_call<'k, 'a>(
    call: &'k CallExpression<'a>,
    scoping: &Scoping,
) -> Option<(&'k CallExpression<'a>, SymbolId)> {
    let (_, params) = arrow_callee(call)?;
    let ([param], [argument]) = (params.as_slice(), call.arguments.as_slice()) else {
        return None;
    };
    let global = argument
        .as_expression()
        .is_some_and(|expr| unbound_global(chosen(expr, 0), scoping, &[GLOBAL]));
    global.then_some((call, *param))
}

fn decoder_call<'k, 'a>(
    call: &'k CallExpression<'a>,
    scoping: &Scoping,
) -> Option<(Vec<SymbolId>, &'k CallExpression<'a>, SymbolId)> {
    let (arrow, params) = arrow_callee(call)?;
    let decoders = call.arguments.iter().all(|argument| {
        argument
            .as_expression()
            .and_then(selected_arrow)
            .is_some_and(|arrow| !arrow.r#async)
    });
    if !decoders || params.is_empty() {
        return None;
    }
    let (global, param) = global_call(sole_call(&arrow.body)?, scoping)?;
    Some((params, global, param))
}

fn prelude_statement(statement: &Statement<'_>) -> bool {
    matches!(
        statement,
        Statement::VariableDeclaration(_) | Statement::ExpressionStatement(_)
    )
}

fn peeled<'k, 'a>(call: &'k CallExpression<'a>) -> Option<(&'k CallExpression<'a>, bool)> {
    let (arrow, params) = arrow_callee(call)?;
    let ArrowFunctionBody::FunctionBody(body) = &arrow.body else {
        return None;
    };
    if !params.is_empty() || !body.directives.is_empty() {
        return None;
    }
    let (last, before) = body.statements.split_last()?;
    let Statement::ExpressionStatement(statement) = last else {
        return None;
    };
    let inner = selected(&statement.expression)?;
    before
        .iter()
        .all(prelude_statement)
        .then_some((inner, !before.is_empty()))
}

pub(super) struct Peeled<'k, 'a> {
    pub(super) call: &'k CallExpression<'a>,
    pub(super) wrappers: usize,
    pub(super) kept: usize,
}

fn unwrapped<'k, 'a>(mut call: &'k CallExpression<'a>) -> Peeled<'k, 'a> {
    let (mut wrappers, mut kept) = (0, 0);
    while wrappers < MAX_WRAPPERS {
        match peeled(call) {
            Some((inner, prelude)) => {
                call = inner;
                wrappers += 1;
                if prelude {
                    kept = wrappers;
                }
            }
            None => break,
        }
    }
    Peeled {
        call,
        wrappers,
        kept,
    }
}

pub(super) fn may_unwrap_later(program: &Program<'_>) -> bool {
    let Some(Statement::ExpressionStatement(statement)) = program.body.last() else {
        return false;
    };
    let Expression::CallExpression(call) = statement.expression.without_parentheses() else {
        return false;
    };
    call.arguments.is_empty() && arrow_callee(call).is_some_and(|(_, params)| params.is_empty())
}

fn wrapped<'k, 'a>(
    statement: &'k Statement<'a>,
    scoping: &Scoping,
) -> Option<(Peeled<'k, 'a>, Vec<SymbolId>)> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::CallExpression(call) = statement.expression.without_parentheses() else {
        return None;
    };
    let peeled = unwrapped(call);
    let (_, params) = arrow_callee(peeled.call)?;
    let texts = peeled.call.arguments.iter().all(|argument| {
        argument
            .as_expression()
            .is_some_and(|expr| !fresh_object(expr) && coercion_text(expr, scoping, 0))
    });
    texts.then_some((peeled, params))
}

pub(super) fn find<'k, 'a>(
    program: &'k Program<'a>,
    scoping: &Scoping,
) -> Option<Envelope<'k, 'a>> {
    let (last, before) = program.body.split_last()?;
    if !before.iter().all(bare_declaration) {
        return None;
    }
    let Some((peeled, outer_params)) = wrapped(last, scoping) else {
        return bare_global(last, before.len(), scoping);
    };
    let outer = peeled.call;
    let (arrow, _) = arrow_callee(outer)?;
    let first = sole_call(&arrow.body)?;
    let layer = match decoder_call(first, scoping) {
        Some((decoder_params, global, global_param)) => Layer {
            decoders: Some(first),
            decoder_params,
            global,
            global_param,
        },
        None => {
            let (global, global_param) = global_call(first, scoping)?;
            Layer {
                decoders: None,
                decoder_params: Vec::new(),
                global,
                global_param,
            }
        }
    };
    Some(Envelope {
        statement: before.len(),
        wrappers: peeled.wrappers,
        kept: peeled.kept,
        outer,
        outer_params,
        layers: 1 + usize::from(layer.decoders.is_some()),
        decoders: layer.decoders,
        decoder_params: layer.decoder_params,
        global: layer.global,
        global_param: layer.global_param,
    })
}

fn bare_global<'k, 'a>(
    statement: &'k Statement<'a>,
    index: usize,
    scoping: &Scoping,
) -> Option<Envelope<'k, 'a>> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::CallExpression(call) = statement.expression.without_parentheses() else {
        return None;
    };
    let peeled = unwrapped(call);
    let (global, global_param) = global_call(peeled.call, scoping)?;
    Some(Envelope {
        statement: index,
        wrappers: peeled.wrappers,
        kept: peeled.kept,
        outer: global,
        outer_params: Vec::new(),
        layers: 0,
        decoders: None,
        decoder_params: Vec::new(),
        global,
        global_param,
    })
}

struct Layer<'k, 'a> {
    decoders: Option<&'k CallExpression<'a>>,
    decoder_params: Vec<SymbolId>,
    global: &'k CallExpression<'a>,
    global_param: SymbolId,
}
