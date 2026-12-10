use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::symbol::SymbolId;

use super::chain::resolves_to;
use super::object_pattern::{decl, stable, Pos, Spent};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyId<'k> {
    Name(&'k str),
    Number(f64),
    Symbol(SymbolId),
}

#[derive(Clone, Debug)]
pub struct Tail {
    pub copy: Pos,
    pub rest: Pos,
    pub statements: Vec<usize>,
}

pub fn member_key<'k>(expression: &'k Expression<'_>, scoping: &Scoping) -> Option<KeyId<'k>> {
    match expression.without_parentheses() {
        Expression::StaticMemberExpression(member) => {
            Some(KeyId::Name(member.property.name.as_str()))
        }
        Expression::ComputedMemberExpression(member) => match &member.expression {
            Expression::StringLiteral(literal) => literal.value.as_str().map(KeyId::Name),
            Expression::NumericLiteral(literal) => Some(KeyId::Number(literal.value)),
            Expression::Identifier(id) => {
                let symbol = scoping.get_reference(id.reference_id.get()?).symbol_id()?;
                stable(symbol, scoping).then_some(KeyId::Symbol(symbol))
            }
            _ => None,
        },
        _ => None,
    }
}

fn member_object<'k, 'a>(expression: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
    match expression.without_parentheses() {
        Expression::StaticMemberExpression(member) if !member.optional => Some(&member.object),
        Expression::ComputedMemberExpression(member) if !member.optional => Some(&member.object),
        _ => None,
    }
}

fn is_symbol(expression: &Expression<'_>, symbol: SymbolId, scoping: &Scoping) -> bool {
    matches!(expression.without_parentheses(), Expression::Identifier(id) if resolves_to(id, symbol, scoping))
}

fn copies(init: Option<&Expression<'_>>, source: SymbolId, scoping: &Scoping) -> bool {
    let Some(Expression::ObjectExpression(object)) = init.map(Expression::without_parentheses)
    else {
        return false;
    };
    matches!(object.properties.as_slice(), [ObjectPropertyKind::SpreadProperty(spread)]
        if is_symbol(&spread.argument, source, scoping))
}

fn deleted<'k>(
    expression: &'k Expression<'_>,
    copy: SymbolId,
    scoping: &Scoping,
) -> Option<KeyId<'k>> {
    let Expression::UnaryExpression(unary) = expression.without_parentheses() else {
        return None;
    };
    if unary.operator != UnaryOperator::Delete {
        return None;
    }
    let object = member_object(&unary.argument)?;
    is_symbol(object, copy, scoping)
        .then(|| member_key(&unary.argument, scoping))
        .flatten()
}

fn same(left: KeyId<'_>, right: KeyId<'_>) -> bool {
    match (left, right) {
        (KeyId::Number(left), KeyId::Number(right)) => left.to_bits() == right.to_bits(),
        (left, right) => left == right,
    }
}

fn keys_match(found: &[Option<KeyId<'_>>], keys: &[KeyId<'_>]) -> bool {
    found.len() == keys.len()
        && found
            .iter()
            .zip(keys)
            .all(|(found, key)| found.is_some_and(|found| same(found, *key)))
}

fn in_sequence(
    target: &VariableDeclarator<'_>,
    copy: SymbolId,
    keys: &[KeyId<'_>],
    scoping: &Scoping,
) -> bool {
    let Some(Expression::SequenceExpression(sequence)) =
        target.init.as_ref().map(Expression::without_parentheses)
    else {
        return false;
    };
    let Some((last, deletes)) = sequence.expressions.split_last() else {
        return false;
    };
    let found: Vec<_> = deletes
        .iter()
        .map(|delete| deleted(delete, copy, scoping))
        .collect();
    is_symbol(last, copy, scoping) && keys_match(&found, keys)
}

fn delete_statement<'k>(
    statement: &'k Statement<'_>,
    copy: SymbolId,
    scoping: &Scoping,
) -> Option<KeyId<'k>> {
    match statement {
        Statement::ExpressionStatement(it) => deleted(&it.expression, copy, scoping),
        _ => None,
    }
}

fn is_var_line(statements: &[Statement<'_>], at: usize) -> bool {
    matches!(statements.get(at), Some(Statement::VariableDeclaration(declaration))
        if declaration.kind == VariableDeclarationKind::Var)
}

fn split_tail(
    statements: &[Statement<'_>],
    spent: &Spent,
    copy_at: Pos,
    copy: SymbolId,
    keys: &[KeyId<'_>],
    scoping: &Scoping,
) -> Option<(Pos, Vec<usize>)> {
    if !spent.last_live(statements, copy_at) {
        return None;
    }
    let mut following =
        (copy_at.at + 1..statements.len()).filter(|at| spent.line_live(statements, *at));
    let lines: Vec<usize> = following.by_ref().take(keys.len()).collect();
    let found: Vec<_> = lines
        .iter()
        .map(|at| delete_statement(&statements[*at], copy, scoping))
        .collect();
    let rest_at = following.next()?;
    if !is_var_line(statements, rest_at) {
        return None;
    }
    let rest = spent.first_live(statements, rest_at)?;
    let target = decl(statements, rest)?;
    let init = target.init.as_ref()?;
    (keys_match(&found, keys) && is_symbol(init, copy, scoping)).then_some((rest, lines))
}

pub fn tail(
    statements: &[Statement<'_>],
    scoping: &Scoping,
    spent: &Spent,
    next: &[Pos],
    source: SymbolId,
    keys: &[KeyId<'_>],
) -> Option<Tail> {
    let copy = *next.first()?;
    let copied = decl(statements, copy)?;
    let BindingPattern::BindingIdentifier(id) = &copied.id else {
        return None;
    };
    let symbol = id.symbol_id.get()?;
    let shaped = copies(copied.init.as_ref(), source, scoping)
        && stable(symbol, scoping)
        && scoping.get_resolved_reference_ids(symbol).len() == keys.len() + 1;
    if !shaped {
        return None;
    }
    let joined = next
        .get(1)
        .copied()
        .filter(|rest| {
            decl(statements, *rest).is_some_and(|target| in_sequence(target, symbol, keys, scoping))
        })
        .map(|rest| (rest, Vec::new()));
    let (rest, lines) =
        joined.or_else(|| split_tail(statements, spent, copy, symbol, keys, scoping))?;
    let target = decl(statements, rest)?;
    matches!(target.id, BindingPattern::BindingIdentifier(_)).then_some(Tail {
        copy,
        rest,
        statements: lines,
    })
}
