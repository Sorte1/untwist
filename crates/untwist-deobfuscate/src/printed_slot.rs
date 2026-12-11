use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use oxc_traverse::{Ancestor, TraverseCtx};

use crate::bindings::resolved_symbol;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Slot {
    Called,
    Constructed,
    Printed,
    Plain,
}

pub(crate) fn slot(ctx: &TraverseCtx<'_, ()>, folded: &Expression<'_>, unsafe_lane: bool) -> Slot {
    let mut nested = false;
    let mut text = unsafe_lane && is_text(folded);
    let mut known_method = false;
    let mut array = false;
    for ancestor in ctx.ancestors() {
        match ancestor {
            Ancestor::ParenthesizedExpressionExpression(_)
            | Ancestor::ChainExpressionExpression(_) => {}
            other if prints_operand(&other) => {
                nested = true;
                known_method = is_known_method(&other, text, array);
                text = text && stays_text(&other);
                array = unsafe_lane && matches!(other, Ancestor::ArrayExpressionElements(_));
            }
            other => {
                let found = match other {
                    Ancestor::CallExpressionCallee(_) if known_method => Slot::Plain,
                    Ancestor::CallExpressionCallee(_)
                    | Ancestor::TaggedTemplateExpressionTag(_) => Slot::Called,
                    Ancestor::NewExpressionCallee(_) => Slot::Constructed,
                    _ if array => Slot::Plain,
                    other => direct(&other),
                };
                return match (found, nested) {
                    (Slot::Plain, _) => Slot::Plain,
                    (_, true) => Slot::Printed,
                    (found, false) => found,
                };
            }
        }
    }
    Slot::Plain
}

fn is_text(expr: &Expression<'_>) -> bool {
    match expr.without_parentheses() {
        Expression::StringLiteral(_) | Expression::TemplateLiteral(_) => true,
        Expression::ConditionalExpression(conditional) => {
            is_text(&conditional.consequent) && is_text(&conditional.alternate)
        }
        Expression::LogicalExpression(logical) => is_text(&logical.left) && is_text(&logical.right),
        Expression::BinaryExpression(binary) => {
            binary.operator == BinaryOperator::Addition
                && (is_text(&binary.left) || is_text(&binary.right))
        }
        _ => false,
    }
}

fn stays_text(ancestor: &Ancestor<'_, '_>) -> bool {
    match ancestor {
        Ancestor::BinaryExpressionLeft(parent) => *parent.operator() == BinaryOperator::Addition,
        Ancestor::BinaryExpressionRight(parent) => *parent.operator() == BinaryOperator::Addition,
        Ancestor::LogicalExpressionLeft(parent) => is_text(parent.right()),
        Ancestor::LogicalExpressionRight(parent) => is_text(parent.left()),
        _ => false,
    }
}

fn is_known_method(ancestor: &Ancestor<'_, '_>, text: bool, array: bool) -> bool {
    use crate::callable_methods::{has, Kind};
    let Ancestor::StaticMemberExpressionObject(parent) = ancestor else {
        return false;
    };
    let name = parent.property().name.as_str();
    (text && has(Kind::Text, name)) || (array && has(Kind::List, name))
}

fn prints_operand(ancestor: &Ancestor<'_, '_>) -> bool {
    matches!(
        ancestor,
        Ancestor::StaticMemberExpressionObject(_)
            | Ancestor::ComputedMemberExpressionObject(_)
            | Ancestor::ComputedMemberExpressionExpression(_)
            | Ancestor::PrivateFieldExpressionObject(_)
            | Ancestor::LogicalExpressionLeft(_)
            | Ancestor::LogicalExpressionRight(_)
            | Ancestor::BinaryExpressionLeft(_)
            | Ancestor::BinaryExpressionRight(_)
            | Ancestor::PrivateInExpressionRight(_)
            | Ancestor::UnaryExpressionArgument(_)
            | Ancestor::SequenceExpressionExpressions(_)
            | Ancestor::ArrayExpressionElements(_)
            | Ancestor::TemplateLiteralExpressions(_)
    )
}

fn direct(ancestor: &Ancestor<'_, '_>) -> Slot {
    let printed = match ancestor {
        Ancestor::SpreadElementArgument(_) | Ancestor::ForOfStatementRight(_) => true,
        Ancestor::YieldExpressionArgument(parent) => *parent.delegate(),
        Ancestor::VariableDeclaratorInit(parent) => destructures(parent.id()),
        Ancestor::AssignmentPatternRight(parent) => destructures(parent.left()),
        Ancestor::FormalParameterInitializer(parent) => destructures(parent.pattern()),
        Ancestor::AssignmentExpressionRight(parent) => destructures_target(parent.left()),
        Ancestor::AssignmentTargetWithDefaultInit(parent) => destructures_target(parent.binding()),
        _ => false,
    };
    match printed {
        true => Slot::Printed,
        false => Slot::Plain,
    }
}

pub(crate) fn destructures(pattern: &BindingPattern<'_>) -> bool {
    matches!(
        pattern,
        BindingPattern::ArrayPattern(_) | BindingPattern::ObjectPattern(_)
    )
}

pub(crate) fn destructures_target(target: &AssignmentTarget<'_>) -> bool {
    matches!(
        target,
        AssignmentTarget::ArrayAssignmentTarget(_) | AssignmentTarget::ObjectAssignmentTarget(_)
    )
}

pub(crate) fn callable(chosen: &Expression<'_>, scoping: &Scoping) -> bool {
    match chosen.without_parentheses() {
        Expression::FunctionExpression(_)
        | Expression::ArrowFunctionExpression(_)
        | Expression::ClassExpression(_) => true,
        Expression::Identifier(id) => {
            resolved_symbol(id, scoping).is_some_and(|symbol| declared_function(symbol, scoping))
        }
        _ => false,
    }
}

pub(crate) fn constructible(chosen: &Expression<'_>) -> bool {
    match chosen.without_parentheses() {
        Expression::FunctionExpression(function) => !function.r#async && !function.generator,
        Expression::ClassExpression(_) => true,
        _ => false,
    }
}

fn declared_function(symbol: SymbolId, scoping: &Scoping) -> bool {
    let flags = scoping.symbol_flags(symbol);
    flags.contains(SymbolFlags::Function)
        && scoping
            .scope_flags(scoping.symbol_scope_id(symbol))
            .is_var()
        && scoping.symbol_redeclarations(symbol).is_empty()
        && scoping
            .get_resolved_references(symbol)
            .all(|reference| !reference.is_write())
}
