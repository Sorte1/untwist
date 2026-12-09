use oxc_allocator::Vec as ArenaVec;
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use untwist_core::pass::Cx;
use untwist_core::semantic::{build_scoping, has_module_syntax, may_call_eval};

use super::refs::literal_value;
use super::root;
use crate::pure_calls::literal_data;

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
            writable && quiet_value(value)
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

fn first_move(program: &Program<'_>, scoping: &Scoping) -> Option<(usize, usize, usize)> {
    let body = root::body(program);
    let root: ScopeId = root::scope(program, scoping);
    let mut settled: Vec<SymbolId> = Vec::new();
    let mut open: Vec<(SymbolId, usize, usize)> = Vec::new();
    for (index, statement) in body.iter().enumerate() {
        if let Some((target, value)) = plain_assignment(statement, scoping) {
            if let Some(at) = open.iter().position(|(symbol, _, _)| *symbol == target) {
                let (symbol, declaration, slot) = open[at];
                if literal_array(value) && written_only_by(symbol, statement, scoping) {
                    return Some((declaration, slot, index));
                }
                open.swap_remove(at);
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
    None
}

fn move_into<'a>(
    body: &mut ArenaVec<'a, Statement<'a>>,
    (declaration, slot, assignment): (usize, usize, usize),
    cx: &Cx<'a, '_>,
) -> bool {
    let ready = matches!(&body[declaration], Statement::VariableDeclaration(d) if d.declarations.len() > slot)
        && matches!(&body[assignment], Statement::ExpressionStatement(e) if matches!(e.expression, Expression::AssignmentExpression(_)));
    if !ready {
        return false;
    }
    let Statement::ExpressionStatement(statement) = body.remove(assignment) else {
        return false;
    };
    let Expression::AssignmentExpression(assign) = statement.unbox().expression else {
        return false;
    };
    let value = assign.unbox().right;
    let Statement::VariableDeclaration(target) = &mut body[declaration] else {
        return false;
    };
    if target.declarations.len() == 1 {
        target.declarations[0].init = Some(value);
        return true;
    }
    let kind = target.kind;
    let mut declarator = target.declarations.remove(slot);
    declarator.init = Some(value);
    let own = Statement::new_variable_declaration(
        declarator.span,
        kind,
        ArenaVec::from_iter_in([declarator], cx),
        false,
        cx,
    );
    body.insert(declaration + 1, own);
    true
}

pub(super) fn settle_literal_arrays<'a>(program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
    if has_module_syntax(program) || may_call_eval(cx.scoping()) {
        return;
    }
    let mut moved = 0;
    while let Some((declaration, slot, assignment)) = first_move(program, cx.scoping()) {
        let done = root::with_body_mut(program, |body| {
            move_into(body, (declaration, slot, assignment), cx)
        });
        *cx.scoping_mut() = build_scoping(program).scoping;
        if !done {
            break;
        }
        moved += 1;
    }
    if moved == 0 {
        return;
    }
    cx.binding_moved();
    cx.changed_by(moved);
}
