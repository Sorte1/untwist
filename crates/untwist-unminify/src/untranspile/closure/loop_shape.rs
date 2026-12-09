use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::operator::{AssignmentOperator, UnaryOperator};
use oxc_syntax::symbol::SymbolId;

use super::chain::resolves_to;

const PROTOTYPE_NAMES: [&str; 12] = [
    "__proto__",
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
    "constructor",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
];

const NOT_BINDABLE: [&str; 15] = [
    "let",
    "static",
    "yield",
    "await",
    "implements",
    "interface",
    "package",
    "private",
    "protected",
    "public",
    "arguments",
    "eval",
    "undefined",
    "Infinity",
    "NaN",
];

pub struct Shape {
    pub object: SymbolId,
    pub heads: Vec<String>,
    pub bodies: Vec<String>,
    pub before: usize,
    pub after: Vec<SymbolId>,
    pub reset: Span,
}

fn bindable(name: &str) -> bool {
    !PROTOTYPE_NAMES.contains(&name)
        && !NOT_BINDABLE.contains(&name)
        && !oxc_syntax::keyword::is_reserved_keyword(name)
}

fn plain_key<'k, 'a>(
    property: &'k ObjectPropertyKind<'a>,
) -> Option<(&'k str, &'k Expression<'a>)> {
    let ObjectPropertyKind::ObjectProperty(property) = property else {
        return None;
    };
    if property.kind != PropertyKind::Init
        || property.method
        || property.shorthand
        || property.computed
    {
        return None;
    }
    let PropertyKey::StaticIdentifier(key) = &property.key else {
        return None;
    };
    bindable(key.name.as_str()).then(|| (key.name.as_str(), &property.value))
}

fn is_void_zero(expression: &Expression<'_>) -> bool {
    matches!(expression.without_parentheses(),
        Expression::UnaryExpression(unary)
            if unary.operator == UnaryOperator::Void
                && matches!(&unary.argument, Expression::NumericLiteral(zero) if zero.value == 0.0))
}

fn copies(expression: &Expression<'_>, name: &str, object: SymbolId, scoping: &Scoping) -> bool {
    matches!(expression.without_parentheses(),
        Expression::StaticMemberExpression(member)
            if !member.optional && member.property.name.as_str() == name
                && matches!(member.object.without_parentheses(),
                    Expression::Identifier(id) if resolves_to(id, object, scoping)))
}

fn reset_of<'k, 'a>(update: &'k Expression<'a>) -> Option<&'k AssignmentExpression<'a>> {
    let first = match update {
        Expression::SequenceExpression(sequence) => sequence.expressions.first()?,
        other => other,
    };
    match first {
        Expression::AssignmentExpression(assign)
            if assign.operator == AssignmentOperator::Assign =>
        {
            Some(assign)
        }
        _ => None,
    }
}

fn reset_symbol(assign: &AssignmentExpression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let AssignmentTarget::AssignmentTargetIdentifier(id) = &assign.left else {
        return None;
    };
    id.reference_id
        .get()
        .and_then(|reference| scoping.get_reference(reference).symbol_id())
}

fn declared(declarator: &VariableDeclarator<'_>) -> Option<SymbolId> {
    match &declarator.id {
        BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
        _ => None,
    }
}

fn names_of<'k, 'a>(object: &'k ObjectExpression<'a>) -> Option<Vec<(String, &'k Expression<'a>)>> {
    let mut names: Vec<(String, &'k Expression<'a>)> = Vec::new();
    for property in &object.properties {
        let (name, value) = plain_key(property)?;
        if names.iter().any(|(seen, _)| seen == name) {
            return None;
        }
        names.push((name.to_string(), value));
    }
    Some(names)
}

fn split_reset(
    reset: &ObjectExpression<'_>,
    heads: &[String],
    object: SymbolId,
    scoping: &Scoping,
) -> Option<Vec<String>> {
    let mut bodies = Vec::new();
    let mut copied = 0;
    for (name, value) in names_of(reset)? {
        if heads.contains(&name) && copies(value, &name, object, scoping) {
            copied += 1;
        } else if !heads.contains(&name) && is_void_zero(value) {
            bodies.push(name);
        } else {
            return None;
        }
    }
    (copied == heads.len()).then_some(bodies)
}

pub fn candidate(it: &ForStatement<'_>, scoping: &Scoping) -> Option<Shape> {
    let Some(ForStatementInit::VariableDeclaration(declaration)) = &it.init else {
        return None;
    };
    if declaration.kind != VariableDeclarationKind::Var {
        return None;
    }
    let assign = reset_of(it.update.as_ref()?)?;
    let object = reset_symbol(assign, scoping)?;
    let Expression::ObjectExpression(reset) = assign.right.without_parentheses() else {
        return None;
    };
    let at = declaration
        .declarations
        .iter()
        .position(|declarator| declared(declarator) == Some(object))?;
    let Some(Expression::ObjectExpression(first)) = declaration.declarations[at]
        .init
        .as_ref()
        .map(Expression::without_parentheses)
    else {
        return None;
    };
    let heads: Vec<String> = names_of(first)?.into_iter().map(|(name, _)| name).collect();
    let bodies = split_reset(reset, &heads, object, scoping)?;
    if heads.is_empty() && bodies.is_empty() {
        return None;
    }
    let rest = &declaration.declarations[at + 1..];
    let mut after: Vec<SymbolId> = rest.iter().filter_map(declared).collect();
    if !heads.is_empty() && after.len() != rest.len() {
        return None;
    }
    if heads.is_empty() {
        after.clear();
    }
    Some(Shape {
        object,
        heads,
        bodies,
        before: at,
        after,
        reset: assign.span,
    })
}

fn inner_function<'k, 'a>(function: &'k Function<'a>) -> Option<&'k Function<'a>> {
    let body = function.body.as_ref()?;
    if !body.directives.is_empty() {
        return None;
    }
    let [Statement::ReturnStatement(ret)] = body.statements.as_slice() else {
        return None;
    };
    match ret.argument.as_ref()?.without_parentheses() {
        Expression::FunctionExpression(inner) => Some(inner),
        _ => None,
    }
}

pub fn iife_of<'k, 'a>(
    call: &'k CallExpression<'a>,
) -> Option<(Vec<SymbolId>, Vec<&'k Expression<'a>>)> {
    let Expression::FunctionExpression(function) = call.callee.without_parentheses() else {
        return None;
    };
    if call.optional
        || function.id.is_some()
        || function.generator
        || function.r#async
        || function.params.rest.is_some()
    {
        return None;
    }
    inner_function(function)?;
    let params: Vec<SymbolId> = function
        .params
        .items
        .iter()
        .map(|param| match &param.pattern {
            BindingPattern::BindingIdentifier(id) if param.initializer.is_none() => {
                id.symbol_id.get()
            }
            _ => None,
        })
        .collect::<Option<_>>()?;
    let args: Vec<&Expression<'a>> = call
        .arguments
        .iter()
        .map(Argument::as_expression)
        .collect::<Option<_>>()?;
    (params.len() == args.len() && !args.is_empty()).then_some((params, args))
}
