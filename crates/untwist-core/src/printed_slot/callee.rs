use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};

use crate::semantic::is_hoisted_block_function;

fn resolved_symbol(id: &IdentifierReference<'_>, scoping: &Scoping) -> Option<SymbolId> {
    scoping.get_reference(id.reference_id.get()?).symbol_id()
}

pub fn callable(chosen: &Expression<'_>, scoping: &Scoping, script: bool) -> bool {
    match chosen.without_parentheses() {
        Expression::FunctionExpression(_)
        | Expression::ArrowFunctionExpression(_)
        | Expression::ClassExpression(_) => true,
        Expression::Identifier(id) => resolved_symbol(id, scoping)
            .is_some_and(|symbol| declared_function(symbol, scoping, script)),
        _ => false,
    }
}

pub fn constructible(chosen: &Expression<'_>) -> bool {
    match chosen.without_parentheses() {
        Expression::FunctionExpression(function) => !function.r#async && !function.generator,
        Expression::ClassExpression(_) => true,
        _ => false,
    }
}

fn declared_function(symbol: SymbolId, scoping: &Scoping, script: bool) -> bool {
    let flags = scoping.symbol_flags(symbol);
    let scope = scoping.symbol_scope_id(symbol);
    flags.contains(SymbolFlags::Function)
        && scoping.scope_flags(scope).is_var()
        && !(script && scope == scoping.root_scope_id())
        && !is_hoisted_block_function(scoping, symbol)
        && scoping.symbol_redeclarations(symbol).is_empty()
        && scoping
            .get_resolved_references(symbol)
            .all(|reference| !reference.is_write())
}
