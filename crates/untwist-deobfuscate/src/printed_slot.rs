use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use oxc_traverse::{Ancestor, TraverseCtx};

use crate::bindings::resolved_symbol;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Slot {
    Callee,
    Printed,
    Plain,
}

pub(crate) fn slot(ctx: &TraverseCtx<'_, ()>) -> Slot {
    let mut chained = false;
    for ancestor in ctx.ancestors() {
        match ancestor {
            Ancestor::ParenthesizedExpressionExpression(_)
            | Ancestor::ChainExpressionExpression(_) => {}
            Ancestor::StaticMemberExpressionObject(_)
            | Ancestor::ComputedMemberExpressionObject(_)
            | Ancestor::PrivateFieldExpressionObject(_) => chained = true,
            Ancestor::CallExpressionCallee(_)
            | Ancestor::NewExpressionCallee(_)
            | Ancestor::TaggedTemplateExpressionTag(_) => {
                return if chained { Slot::Printed } else { Slot::Callee };
            }
            other => return direct(&other),
        }
    }
    Slot::Plain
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
