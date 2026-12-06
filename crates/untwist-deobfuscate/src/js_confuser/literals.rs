use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use untwist_eval::fold::Const;

use super::refs::{literal_value, Refs};

fn runs_no_code(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::FunctionDeclaration(_) => true,
        Statement::VariableDeclaration(d) => d.declarations.iter().all(|declarator| {
            matches!(declarator.id, BindingPattern::BindingIdentifier(_))
                && declarator
                    .init
                    .as_ref()
                    .is_none_or(|init| literal_value(init).is_some())
        }),
        _ => false,
    }
}

fn literal_values(statement: &Statement<'_>) -> Option<(SymbolId, Vec<Const>)> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    let [declarator] = declaration.declarations.as_slice() else {
        return None;
    };
    let (BindingPattern::BindingIdentifier(id), Some(Expression::ArrayExpression(array))) =
        (&declarator.id, &declarator.init)
    else {
        return None;
    };
    let values = array
        .elements
        .iter()
        .map(|element| element.as_expression().and_then(literal_value))
        .collect::<Option<Vec<Const>>>()?;
    Some((id.symbol_id.get()?, values))
}

pub(super) fn root_literals(
    body: &[Statement<'_>],
    refs: &Refs<'_>,
    scoping: &Scoping,
) -> Option<(SymbolId, Vec<Const>)> {
    for statement in body {
        if let Some((symbol, values)) = literal_values(statement) {
            let reads = refs.index_reads.get(&symbol).map_or(0, Vec::len);
            let only_read = refs.stable(symbol, scoping) && refs.of(symbol).len() == reads;
            return only_read.then_some((symbol, values));
        }
        if !runs_no_code(statement) {
            return None;
        }
    }
    None
}
