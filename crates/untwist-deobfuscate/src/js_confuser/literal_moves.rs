use oxc_allocator::Vec as ArenaVec;
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::FxHashMap;
use untwist_core::pass::Cx;
use untwist_core::semantic::{build_scoping, has_module_syntax, may_call_eval};

use super::refs::literal_value;
use super::root;
use crate::pure_calls::literal_data;

const NON_WRITABLE_GLOBALS: [&str; 3] = ["undefined", "NaN", "Infinity"];

fn bare_declarators(statement: &Statement<'_>) -> Vec<(usize, SymbolId)> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return Vec::new();
    };
    if !matches!(
        declaration.kind,
        VariableDeclarationKind::Var | VariableDeclarationKind::Let
    ) {
        return Vec::new();
    }
    declaration
        .declarations
        .iter()
        .enumerate()
        .filter_map(
            |(at, declarator)| match (&declarator.id, &declarator.init) {
                (BindingPattern::BindingIdentifier(id), None) => Some((at, id.symbol_id.get()?)),
                _ => None,
            },
        )
        .collect()
}

fn plain_assignment<'k, 'a>(
    statement: &'k Statement<'a>,
    scoping: &Scoping,
) -> Option<(SymbolId, &'k Expression<'a>)> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = &statement.expression else {
        return None;
    };
    let AssignmentTarget::AssignmentTargetIdentifier(target) = &assign.left else {
        return None;
    };
    if assign.operator != AssignmentOperator::Assign {
        return None;
    }
    let symbol = scoping
        .get_reference(target.reference_id.get()?)
        .symbol_id()?;
    Some((symbol, &assign.right))
}

fn literal_array(expr: &Expression<'_>) -> bool {
    let Expression::ArrayExpression(array) = expr else {
        return false;
    };
    array
        .elements
        .iter()
        .all(|element| element.as_expression().and_then(literal_value).is_some())
}

fn quiet(statement: &Statement<'_>, scoping: &Scoping, settled: &[SymbolId]) -> bool {
    match statement {
        Statement::FunctionDeclaration(_) => true,
        Statement::VariableDeclaration(declaration) => declaration.declarations.iter().all(|d| {
            matches!(d.id, BindingPattern::BindingIdentifier(_))
                && d.init.as_ref().is_none_or(quiet_value)
        }),
        _ => plain_assignment(statement, scoping).is_some_and(|(target, value)| {
            let flags = scoping.symbol_flags(target);
            let writable = flags.contains(SymbolFlags::FunctionScopedVariable)
                || (flags.contains(SymbolFlags::BlockScopedVariable)
                    && !flags.contains(SymbolFlags::ConstVariable)
                    && settled.contains(&target));
            writable
                && !NON_WRITABLE_GLOBALS.contains(&scoping.symbol_name(target))
                && quiet_value(value)
        }),
    }
}

fn quiet_value(value: &Expression<'_>) -> bool {
    matches!(
        value.without_parentheses(),
        Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_)
    ) || literal_data(value, true)
}

fn written_only_by(symbol: SymbolId, assignment: &Statement<'_>, scoping: &Scoping) -> bool {
    let Statement::ExpressionStatement(statement) = assignment else {
        return false;
    };
    let Expression::AssignmentExpression(assign) = &statement.expression else {
        return false;
    };
    let AssignmentTarget::AssignmentTargetIdentifier(target) = &assign.left else {
        return false;
    };
    let writes: Vec<_> = scoping
        .get_resolved_reference_ids(symbol)
        .iter()
        .copied()
        .filter(|id| scoping.get_reference(*id).is_write())
        .collect();
    let Some(own) = target.reference_id.get() else {
        return false;
    };
    writes.as_slice() == [own].as_slice() && scoping.symbol_redeclarations(symbol).is_empty()
}

type Move = (usize, usize, usize);

fn moves(program: &Program<'_>, scoping: &Scoping) -> Vec<Move> {
    let body = root::body(program);
    let root: ScopeId = root::scope(program, scoping);
    let mut found = Vec::new();
    let mut settled: Vec<SymbolId> = Vec::new();
    let mut open: Vec<(SymbolId, usize, usize)> = Vec::new();
    for (index, statement) in body.iter().enumerate() {
        if let Some((target, value)) = plain_assignment(statement, scoping) {
            if let Some(at) = open.iter().position(|(symbol, _, _)| *symbol == target) {
                let (symbol, declaration, slot) = open.swap_remove(at);
                if literal_array(value) && written_only_by(symbol, statement, scoping) {
                    found.push((declaration, slot, index));
                    continue;
                }
            }
        }
        if !quiet(statement, scoping, &settled) {
            open.clear();
        }
        if let Statement::VariableDeclaration(declaration) = statement {
            settled.extend(declaration.declarations.iter().filter_map(|d| match &d.id {
                BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
                _ => None,
            }));
        }
        open.extend(
            bare_declarators(statement)
                .into_iter()
                .filter(|(_, symbol)| scoping.symbol_scope_id(*symbol) == root)
                .map(|(slot, symbol)| (symbol, index, slot)),
        );
    }
    found
}

fn take_value<'a>(statement: Statement<'a>) -> Option<Expression<'a>> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = statement.unbox().expression else {
        return None;
    };
    Some(assign.unbox().right)
}

fn settle_declaration<'a>(
    statement: &mut Statement<'a>,
    values: Vec<(usize, Expression<'a>)>,
    cx: &Cx<'a, '_>,
) -> Vec<Statement<'a>> {
    let Statement::VariableDeclaration(target) = statement else {
        return Vec::new();
    };
    let kind = target.kind;
    let mut alive: Vec<usize> = (0..target.declarations.len()).collect();
    let mut own = Vec::new();
    for (slot, value) in values {
        let Some(at) = alive.iter().position(|s| *s == slot) else {
            continue;
        };
        if alive.len() == 1 {
            target.declarations[at].init = Some(value);
            continue;
        }
        alive.remove(at);
        let mut declarator = target.declarations.remove(at);
        declarator.init = Some(value);
        own.insert(
            0,
            Statement::new_variable_declaration(
                declarator.span,
                kind,
                ArenaVec::from_iter_in([declarator], cx),
                false,
                cx,
            ),
        );
    }
    own
}

fn apply<'a>(body: &mut ArenaVec<'a, Statement<'a>>, found: &[Move], cx: &Cx<'a, '_>) -> usize {
    let mut taken: Vec<Option<Statement<'a>>> = body.drain(..).map(Some).collect();
    let mut values: FxHashMap<usize, Vec<(usize, Expression<'a>)>> = FxHashMap::default();
    let mut moved = 0;
    for &(declaration, slot, assignment) in found {
        if let Some(value) = taken[assignment].take().and_then(take_value) {
            values.entry(declaration).or_default().push((slot, value));
            moved += 1;
        }
    }
    for (index, statement) in taken.into_iter().enumerate() {
        let Some(mut statement) = statement else {
            continue;
        };
        let own = values
            .remove(&index)
            .map(|values| settle_declaration(&mut statement, values, cx))
            .unwrap_or_default();
        body.push(statement);
        body.extend(own);
    }
    moved
}

pub(super) fn settle_literal_arrays<'a>(program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
    if has_module_syntax(program) || may_call_eval(cx.scoping()) {
        return;
    }
    let found = moves(program, cx.scoping());
    if found.is_empty() {
        return;
    }
    let moved = root::with_body_mut(program, |body| apply(body, &found, cx));
    *cx.scoping_mut() = build_scoping(program).scoping;
    if moved == 0 {
        return;
    }
    cx.binding_moved();
    cx.changed_by(moved);
}

#[cfg(test)]
mod tests {
    use super::moves;
    use untwist_core::parse::parse_program;
    use untwist_core::semantic::build_scoping;

    fn found(source: &str) -> Vec<(usize, usize, usize)> {
        let alloc = oxc_allocator::Allocator::default();
        let parsed = parse_program(&alloc, source);
        let scoping = build_scoping(&parsed.program).scoping;
        moves(&parsed.program, &scoping)
    }

    #[test]
    fn every_move_is_found_in_one_forward_scan() {
        assert_eq!(
            found("var A, B;var C;A=[1];C=[2];B=[3];console.log(A,B,C);"),
            [(0, 0, 2), (1, 0, 3), (0, 1, 4)]
        );
    }

    #[test]
    fn an_assignment_to_a_non_writable_global_name_is_not_quiet() {
        assert!(found("var undefined;var A;undefined=1;A=[1];").is_empty());
        assert!(found("var NaN;var A;NaN=1;A=[1];").is_empty());
        assert_eq!(found("var u;var A;u=1;A=[1];"), [(1, 0, 3)]);
    }
}
