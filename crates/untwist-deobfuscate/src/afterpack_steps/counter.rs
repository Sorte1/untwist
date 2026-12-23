use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::FxHashSet;

use super::key;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Counter {
    pub(super) count: SymbolId,
    pub(super) step: SymbolId,
    pub(super) declarators: [Span; 2],
}

fn leading_declarators<'k, 'a>(
    statements: &'k [Statement<'a>],
) -> Option<[&'k VariableDeclarator<'a>; 2]> {
    let mut declarators = statements
        .iter()
        .map_while(|statement| match statement {
            Statement::VariableDeclaration(declaration) => Some(declaration.declarations.iter()),
            _ => None,
        })
        .flatten();
    Some([declarators.next()?, declarators.next()?])
}

fn bound(declarator: &VariableDeclarator<'_>) -> Option<SymbolId> {
    match &declarator.id {
        BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
        _ => None,
    }
}

fn reference_symbol(id: &IdentifierReference<'_>, scoping: &Scoping) -> Option<SymbolId> {
    scoping.get_reference(id.reference_id.get()?).symbol_id()
}

fn is_numeric_operator(operator: BinaryOperator) -> bool {
    matches!(
        operator,
        BinaryOperator::Addition
            | BinaryOperator::Subtraction
            | BinaryOperator::Multiplication
            | BinaryOperator::BitwiseAnd
            | BinaryOperator::BitwiseOR
            | BinaryOperator::BitwiseXOR
            | BinaryOperator::ShiftLeft
            | BinaryOperator::ShiftRight
            | BinaryOperator::ShiftRightZeroFill
    )
}

fn numeric_of(expr: &Expression<'_>, count: SymbolId, scoping: &Scoping) -> bool {
    match expr.without_parentheses() {
        Expression::NumericLiteral(_) => true,
        Expression::Identifier(id) => reference_symbol(id, scoping) == Some(count),
        Expression::BinaryExpression(binary) => {
            is_numeric_operator(binary.operator)
                && numeric_of(&binary.left, count, scoping)
                && numeric_of(&binary.right, count, scoping)
        }
        _ => false,
    }
}

fn steps(init: &Expression<'_>, count: SymbolId, scoping: &Scoping) -> bool {
    let Expression::ArrowFunctionExpression(arrow) = init.without_parentheses() else {
        return false;
    };
    let Some(body) = arrow.get_expression() else {
        return false;
    };
    let Expression::AssignmentExpression(assignment) = body.without_parentheses() else {
        return false;
    };
    let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
        return false;
    };
    !arrow.r#async
        && arrow.params.items.is_empty()
        && arrow.params.rest.is_none()
        && assignment.operator == AssignmentOperator::Assign
        && reference_symbol(target, scoping) == Some(count)
        && numeric_of(&assignment.right, count, scoping)
}

struct Mentions<'s> {
    scoping: &'s Scoping,
    symbol: SymbolId,
    found: usize,
}

impl<'a> Visit<'a> for Mentions<'_> {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if reference_symbol(it, self.scoping) == Some(self.symbol) {
            self.found += 1;
        }
        walk::walk_identifier_reference(self, it);
    }
}

fn mentions(expr: &Expression<'_>, symbol: SymbolId, scoping: &Scoping) -> usize {
    let mut mentions = Mentions {
        scoping,
        symbol,
        found: 0,
    };
    mentions.visit_expression(expr);
    mentions.found
}

fn single(symbol: SymbolId, scoping: &Scoping, scope: ScopeId) -> bool {
    scoping.symbol_scope_id(symbol) == scope && scoping.symbol_redeclarations(symbol).is_empty()
}

fn counts_with(flags: SymbolFlags) -> bool {
    flags.intersects(SymbolFlags::FunctionScopedVariable | SymbolFlags::BlockScopedVariable)
        && !flags.contains(SymbolFlags::ConstVariable)
}

fn steps_with(flags: SymbolFlags) -> bool {
    flags.intersects(SymbolFlags::FunctionScopedVariable | SymbolFlags::BlockScopedVariable)
}

pub(super) struct Root<'r> {
    pub(super) runs_first: bool,
    pub(super) exported: &'r FxHashSet<SymbolId>,
}

fn scope_allowed(scoping: &Scoping, scope: ScopeId, root: &Root<'_>) -> bool {
    match scope == scoping.root_scope_id() {
        true => root.runs_first,
        false => scoping.scope_flags(scope).is_function(),
    }
}

pub(super) fn find(
    statements: &[Statement<'_>],
    scoping: &Scoping,
    scope: ScopeId,
    root: &Root<'_>,
) -> Option<Counter> {
    if !scope_allowed(scoping, scope, root) {
        return None;
    }
    let [first, second] = leading_declarators(statements).or_else(|| {
        let after_key = key::prelude_len(statements, scoping, scope);
        leading_declarators(&statements[after_key..])
    })?;
    let (count, step) = (bound(first)?, bound(second)?);
    if root.exported.contains(&count) || root.exported.contains(&step) {
        return None;
    }
    let start = first.init.as_ref()?;
    let init = second.init.as_ref()?;
    let counted = matches!(start.without_parentheses(), Expression::NumericLiteral(_))
        && counts_with(scoping.symbol_flags(count))
        && steps_with(scoping.symbol_flags(step))
        && single(count, scoping, scope)
        && single(step, scoping, scope)
        && steps(init, count, scoping)
        && mentions(init, count, scoping) == scoping.get_resolved_reference_ids(count).len()
        && scoping
            .get_resolved_references(step)
            .all(|reference| reference.is_read() && !reference.is_write());
    let declarators = [first.span(), second.span()];
    let usable = declarators.iter().all(|span| !span.is_empty());
    (counted && usable).then_some(Counter {
        count,
        step,
        declarators,
    })
}
