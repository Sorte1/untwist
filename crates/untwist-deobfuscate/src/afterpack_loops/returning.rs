use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;

use super::rewrite::returned_call;
use crate::bindings::resolved_symbol;

fn names(expr: &Expression<'_>, symbol: SymbolId, scoping: &Scoping) -> bool {
    matches!(expr.without_parentheses(), Expression::Identifier(id) if resolved_symbol(id, scoping) == Some(symbol))
}

fn tested(test: &Expression<'_>, result: SymbolId, scoping: &Scoping) -> Option<SymbolId> {
    let Expression::BinaryExpression(compare) = test.without_parentheses() else {
        return None;
    };
    if compare.operator != BinaryOperator::StrictInequality {
        return None;
    }
    let other = match (&compare.left, &compare.right) {
        (left, right) if names(left, result, scoping) => right,
        (left, right) if names(right, result, scoping) => left,
        _ => return None,
    };
    match other.without_parentheses() {
        Expression::Identifier(id) => resolved_symbol(id, scoping),
        _ => None,
    }
}

fn returns_first(statement: &Statement<'_>, result: SymbolId, scoping: &Scoping) -> bool {
    let statement = match statement {
        Statement::BlockStatement(block) => match block.body.as_slice() {
            [only] => only,
            _ => return false,
        },
        other => other,
    };
    let Statement::ReturnStatement(ret) = statement else {
        return false;
    };
    let Some(Expression::ComputedMemberExpression(member)) =
        ret.argument.as_ref().map(Expression::without_parentheses)
    else {
        return false;
    };
    let first = matches!(member.expression.without_parentheses(), Expression::NumericLiteral(n) if n.value == 0.0);
    !member.optional && first && names(&member.object, result, scoping)
}

fn result_of(statement: &Statement<'_>) -> Option<SymbolId> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    if declaration.kind == VariableDeclarationKind::Var {
        return None;
    }
    match &declaration.declarations.first()?.id {
        BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
        _ => None,
    }
}

pub(super) fn returned<'k, 'a>(
    statement: &'k Statement<'a>,
    guard: &Statement<'_>,
    scoping: &Scoping,
) -> Option<(&'k CallExpression<'a>, SymbolId)> {
    let call = returned_call(statement)?;
    let result = result_of(statement)?;
    let Statement::IfStatement(branch) = guard else {
        return None;
    };
    if branch.alternate.is_some() || scoping.get_resolved_reference_ids(result).len() != 2 {
        return None;
    }
    let undefined = tested(&branch.test, result, scoping)?;
    returns_first(&branch.consequent, result, scoping).then_some((call, undefined))
}
