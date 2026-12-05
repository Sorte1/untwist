use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;

pub fn resolves_to(id: &IdentifierReference<'_>, symbol: SymbolId, scoping: &Scoping) -> bool {
    id.reference_id
        .get()
        .and_then(|reference| scoping.get_reference(reference).symbol_id())
        == Some(symbol)
}

pub fn path_of(expression: &Expression<'_>, root: SymbolId, scoping: &Scoping) -> Option<String> {
    let Expression::StaticMemberExpression(member) = expression.without_parentheses() else {
        return None;
    };
    member_path(member, root, scoping)
}

pub fn member_path(
    member: &StaticMemberExpression<'_>,
    root: SymbolId,
    scoping: &Scoping,
) -> Option<String> {
    if member.optional {
        return None;
    }
    let property = member.property.name.as_str();
    match member.object.without_parentheses() {
        Expression::Identifier(id) if resolves_to(id, root, scoping) => Some(property.to_string()),
        Expression::StaticMemberExpression(inner) => {
            let mut path = member_path(inner, root, scoping)?;
            path.push('.');
            path.push_str(property);
            Some(path)
        }
        _ => None,
    }
}

pub fn callee_path(callee: &Expression<'_>, root: SymbolId, scoping: &Scoping) -> Option<String> {
    match callee.without_parentheses() {
        Expression::SequenceExpression(sequence) if sequence.expressions.len() == 2 => {
            let first = sequence.expressions.first()?;
            if !matches!(first.without_parentheses(), Expression::NumericLiteral(_)) {
                return None;
            }
            path_of(sequence.expressions.last()?, root, scoping)
        }
        other => path_of(other, root, scoping),
    }
}
