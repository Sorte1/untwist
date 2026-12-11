use oxc_allocator::{TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_span::SPAN;
use untwist_core::pass::Cx;

use super::destructure::Gate;
use super::global::is_site;
use super::iterate::unsequenced;

fn source_of<'k, 'a>(
    init: &'k Expression<'a>,
    gate: &Gate<'_>,
    cx: &Cx<'a, '_>,
) -> Option<&'k Expression<'a>> {
    let Expression::StaticMemberExpression(value) = init.without_parentheses() else {
        return None;
    };
    let Expression::CallExpression(next) = value.object.without_parentheses() else {
        return None;
    };
    let Expression::StaticMemberExpression(step) = next.callee.without_parentheses() else {
        return None;
    };
    let Expression::CallExpression(make) = step.object.without_parentheses() else {
        return None;
    };
    if make.arguments.len() != 1 {
        return None;
    }
    let fits = !value.optional
        && value.property.name.as_str() == "value"
        && !next.optional
        && next.arguments.is_empty()
        && !step.optional
        && step.property.name.as_str() == "next"
        && !make.optional
        && unsequenced(&make.callee)
            .is_some_and(|callee| is_site(callee, &gate.make, gate.runtime, cx.scoping()));
    fits.then(|| make.arguments.first()?.as_expression())
        .flatten()
}

fn literal(source: &Expression<'_>) -> bool {
    match source.without_parentheses() {
        Expression::ArrayExpression(array) => array
            .elements
            .iter()
            .all(|element| !matches!(element, ArrayExpressionElement::SpreadElement(_))),
        Expression::StringLiteral(_) => true,
        _ => false,
    }
}

fn rewrite<'a>(declarator: &mut VariableDeclarator<'a>, gate: &Gate<'_>, cx: &Cx<'a, '_>) -> bool {
    let Some(init) = declarator.init.as_ref() else {
        return false;
    };
    let Some(source) = source_of(init, gate, cx) else {
        return false;
    };
    if gate.literal_only && !literal(source) {
        return false;
    }
    let Some(Expression::StaticMemberExpression(mut value)) = declarator.init.take() else {
        return false;
    };
    let Expression::CallExpression(mut next) = value.object.take_in(cx) else {
        return false;
    };
    let Expression::StaticMemberExpression(mut step) = next.callee.take_in(cx) else {
        return false;
    };
    let Expression::CallExpression(mut make) = step.object.take_in(cx) else {
        return false;
    };
    let Some(source) = make
        .arguments
        .first_mut()
        .and_then(Argument::as_expression_mut)
        .map(|argument| argument.take_in(cx))
    else {
        return false;
    };
    let dummy = BindingPattern::new_binding_identifier(SPAN, "", cx);
    let target = std::mem::replace(&mut declarator.id, dummy);
    let elements = AVec::from_iter_in([Some(target)], cx);
    declarator.id = BindingPattern::new_array_pattern(SPAN, elements, None, cx);
    declarator.init = Some(source);
    true
}

pub fn rewrite_list<'a>(
    statements: &mut AVec<'a, Statement<'a>>,
    gate: &Gate<'_>,
    cx: &Cx<'a, '_>,
) -> usize {
    let mut changes = 0;
    for statement in statements.iter_mut() {
        let Statement::VariableDeclaration(declaration) = statement else {
            continue;
        };
        if declaration.kind != VariableDeclarationKind::Var {
            continue;
        }
        for declarator in declaration.declarations.iter_mut() {
            changes += usize::from(rewrite(declarator, gate, cx));
        }
    }
    changes
}
