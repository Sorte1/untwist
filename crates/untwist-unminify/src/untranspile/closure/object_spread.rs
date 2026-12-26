use oxc_allocator::{TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::SPAN;
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::symbol::SymbolFlags;
use untwist_core::pass::Cx;

use crate::key_order::{add_brackets, brackets_v8_needs_for_the_helper_order, Comparisons, Source};

use super::global::is_site;
use super::iterate::unsequenced;
use super::runtime::{Key, Runtime};

pub struct SpreadGate<'r> {
    pub runtime: &'r Runtime,
    pub key: Key,
}

fn stable_identifier(id: &IdentifierReference<'_>, scoping: &Scoping) -> bool {
    id.reference_id
        .get()
        .and_then(|reference| scoping.get_reference(reference).symbol_id())
        .is_some_and(|symbol| {
            initialised_early(scoping.symbol_flags(symbol))
                && scoping
                    .get_resolved_references(symbol)
                    .all(|reference| !reference.is_write())
        })
}

fn initialised_early(flags: SymbolFlags) -> bool {
    flags.is_function_scoped_declaration() || flags.is_function()
}

fn settled(expression: &Expression<'_>, scoping: &Scoping) -> bool {
    match expression.without_parentheses() {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::FunctionExpression(_)
        | Expression::ArrowFunctionExpression(_) => true,
        Expression::UnaryExpression(unary) => {
            unary.operator == UnaryOperator::Void && settled(&unary.argument, scoping)
        }
        Expression::Identifier(id) => stable_identifier(id, scoping),
        Expression::ArrayExpression(array) => array.elements.iter().all(|element| match element {
            ArrayExpressionElement::SpreadElement(_) => false,
            ArrayExpressionElement::Elision(_) => true,
            other => other
                .as_expression()
                .is_some_and(|inner| settled(inner, scoping)),
        }),
        Expression::ObjectExpression(object) => {
            object.properties.iter().all(|property| match property {
                ObjectPropertyKind::ObjectProperty(property) => {
                    key_settled(&property.key) && settled(&property.value, scoping)
                }
                ObjectPropertyKind::SpreadProperty(_) => false,
            })
        }
        _ => false,
    }
}

fn key_settled(key: &PropertyKey<'_>) -> bool {
    matches!(
        key,
        PropertyKey::StaticIdentifier(_)
            | PropertyKey::StringLiteral(_)
            | PropertyKey::NumericLiteral(_)
    )
}

fn plain_key(property: &ObjectProperty<'_>) -> bool {
    let named = match &property.key {
        PropertyKey::StaticIdentifier(name) => Some(name.name.as_str()),
        PropertyKey::StringLiteral(literal) => literal.value.as_str(),
        PropertyKey::NumericLiteral(_) => Some(""),
        _ => None,
    };
    !property.computed && named.is_some_and(|name| name != "__proto__")
}

fn flattens(expression: &Expression<'_>) -> bool {
    matches!(expression.without_parentheses(), Expression::ObjectExpression(object)
        if object.properties.iter().all(|property| matches!(property,
            ObjectPropertyKind::ObjectProperty(property)
                if property.kind == PropertyKind::Init && !property.method && plain_key(property))))
}

fn operands<'k, 'a>(
    expression: &'k Expression<'a>,
    gate: &SpreadGate<'_>,
    scoping: &Scoping,
) -> Option<&'k [Argument<'a>]> {
    let Expression::CallExpression(call) = expression.without_parentheses() else {
        return None;
    };
    let callee = unsequenced(&call.callee)?;
    let fits = !call.optional
        && is_site(callee, &gate.key, gate.runtime, scoping)
        && call.arguments.iter().all(Argument::is_expression);
    let [Argument::ObjectExpression(target), rest @ ..] = call.arguments.as_slice() else {
        return None;
    };
    let ordered = rest
        .iter()
        .skip(1)
        .filter_map(Argument::as_expression)
        .all(|operand| settled(operand, scoping));
    (fits && target.properties.is_empty() && !rest.is_empty() && ordered).then_some(rest)
}

fn unwrap_parens(expression: Expression<'_>) -> Expression<'_> {
    match expression {
        Expression::ParenthesizedExpression(inner) => unwrap_parens(inner.unbox().expression),
        other => other,
    }
}

fn source_of<'k, 'a>(operand: &'k Expression<'a>) -> Source<'k, 'a> {
    match operand.without_parentheses() {
        Expression::ObjectExpression(object) if flattens(operand) => {
            Source::Members(&object.properties)
        }
        _ => Source::Copied,
    }
}

pub fn rewrite<'a>(
    expression: &mut Expression<'a>,
    gate: &SpreadGate<'_>,
    comparisons: &mut Comparisons,
    cx: &Cx<'a, '_>,
) -> Option<()> {
    let sources: Vec<Source<'_, 'a>> = operands(expression, gate, cx.scoping())?
        .iter()
        .filter_map(Argument::as_expression)
        .map(source_of)
        .collect();
    let brackets = brackets_v8_needs_for_the_helper_order(&sources, comparisons)?;
    let Expression::CallExpression(call) = expression.take_in(cx) else {
        return None;
    };
    let mut properties = AVec::new_in(cx);
    for argument in call.unbox().arguments.into_iter().skip(1) {
        let operand = unwrap_parens(Expression::try_from(argument).ok()?);
        if flattens(&operand) {
            let Expression::ObjectExpression(object) = operand else {
                return None;
            };
            properties.extend(object.unbox().properties);
        } else {
            properties.push(ObjectPropertyKind::new_spread_property(SPAN, operand, cx));
        }
    }
    add_brackets(&mut properties, &brackets, cx);
    *expression = Expression::new_object_expression(SPAN, properties, cx);
    Some(())
}
