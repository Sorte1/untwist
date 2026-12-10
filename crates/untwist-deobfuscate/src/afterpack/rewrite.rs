use oxc_allocator::{GetAllocator, TakeIn};
use oxc_ast::ast::*;
use oxc_ast::builder::GetAstBuilder;
use oxc_semantic::Scoping;
use oxc_span::Span;
use untwist_core::ast_util::edit::ExprEdits;
use untwist_core::pass::Cx;
use untwist_eval::fold::{const_to_expression, Const};

use super::envelope::literal_truth;
use super::plan::Plan;

const GLOBAL: &str = "globalThis";

pub(super) fn edits<'a>(
    plan: &Plan,
    keys: &[(Span, Const)],
    builder: &impl GetAstBuilder<'a>,
) -> Option<ExprEdits<'a>> {
    let mut edits = ExprEdits::new();
    for (span, value) in plan.decoded.iter().chain(keys) {
        if !edits.insert(*span, const_to_expression(value, *span, builder)?) {
            return None;
        }
    }
    for span in &plan.globals {
        if !edits.insert(*span, Expression::new_identifier(*span, GLOBAL, builder)) {
            return None;
        }
    }
    Some(edits)
}

fn sole_call<'k, 'a>(call: &'k mut CallExpression<'a>) -> Option<&'k mut CallExpression<'a>> {
    let arrow = selected_arrow(&mut call.callee)?;
    let ArrowFunctionBody::FunctionBody(body) = &mut arrow.body else {
        return None;
    };
    let [Statement::ExpressionStatement(statement)] = body.statements.as_mut_slice() else {
        return None;
    };
    selected(&mut statement.expression)
}

fn taken_mut<'k, 'a>(
    conditional: &'k mut ConditionalExpression<'a>,
) -> Option<&'k mut Expression<'a>> {
    Some(match literal_truth(&conditional.test)? {
        true => &mut conditional.consequent,
        false => &mut conditional.alternate,
    })
}

fn selected_arrow<'k, 'a>(
    mut expr: &'k mut Expression<'a>,
) -> Option<&'k mut ArrowFunctionExpression<'a>> {
    loop {
        match expr.without_parentheses_mut() {
            Expression::ArrowFunctionExpression(arrow) => return Some(arrow),
            Expression::ConditionalExpression(conditional) => expr = taken_mut(conditional)?,
            _ => return None,
        }
    }
}

fn selected<'k, 'a>(mut expr: &'k mut Expression<'a>) -> Option<&'k mut CallExpression<'a>> {
    loop {
        match expr.without_parentheses_mut() {
            Expression::CallExpression(call) => return Some(call),
            Expression::ConditionalExpression(conditional) => expr = taken_mut(conditional)?,
            _ => return None,
        }
    }
}

fn drop_global_param(call: &mut CallExpression<'_>) {
    if let Some(arrow) = selected_arrow(&mut call.callee) {
        arrow.params.items.clear();
        call.arguments.clear();
    }
}

fn last_slot<'k, 'a>(slot: &'k mut Expression<'a>) -> Option<&'k mut Expression<'a>> {
    let Expression::CallExpression(call) = slot.without_parentheses_mut() else {
        return None;
    };
    let Expression::ArrowFunctionExpression(arrow) = call.callee.without_parentheses_mut() else {
        return None;
    };
    let ArrowFunctionBody::FunctionBody(body) = &mut arrow.body else {
        return None;
    };
    match body.statements.last_mut()? {
        Statement::ExpressionStatement(statement) => Some(&mut statement.expression),
        _ => None,
    }
}

pub(super) fn unwrap<'a>(
    plan: &Plan,
    program: &mut Program<'a>,
    allocator: &impl GetAllocator<'a>,
) -> bool {
    let Some(Statement::ExpressionStatement(statement)) = program.body.get_mut(plan.statement)
    else {
        return false;
    };
    let mut slot: &mut Expression<'a> = &mut statement.expression;
    for _ in 0..plan.kept {
        let Some(next) = last_slot(slot) else {
            return false;
        };
        slot = next;
    }
    let Expression::CallExpression(outer) = slot.without_parentheses_mut() else {
        return false;
    };
    let mut outer: &mut CallExpression<'a> = outer;
    for _ in plan.kept..plan.wrappers {
        let Some(inner) = sole_call(outer) else {
            return false;
        };
        outer = inner;
    }
    let Some(global) = sole_call(outer).and_then(sole_call) else {
        return false;
    };
    if !plan.globals.is_empty() {
        drop_global_param(global);
    }
    let taken = global.take_in(allocator);
    *slot = Expression::CallExpression(oxc_allocator::Box::new_in(taken, allocator));
    true
}

pub(super) fn apply_edits<'a>(
    edits: ExprEdits<'a>,
    program: &mut Program<'a>,
    allocator: &'a oxc_allocator::Allocator,
    scoping: &mut Scoping,
) -> Option<usize> {
    let wanted = edits.len();
    let applied = edits.apply(program, allocator, scoping);
    (applied == wanted).then_some(applied)
}

pub(super) struct Rewritten {
    pub(super) changes: usize,
    pub(super) unwrapped: bool,
}

pub(super) fn rewrite<'a>(
    program: &mut Program<'a>,
    cx: &mut Cx<'a, '_>,
    plan: &Plan,
) -> Rewritten {
    let Some(edits) = edits(plan, &[], &*cx) else {
        return Rewritten {
            changes: 0,
            unwrapped: false,
        };
    };
    let wanted = edits.len();
    let allocator = cx.allocator();
    let applied = edits.apply(program, allocator, cx.scoping_mut());
    let unwrapped = applied == wanted && plan.unwrap && unwrap(plan, program, &*cx);
    Rewritten {
        changes: applied + usize::from(unwrapped),
        unwrapped,
    }
}
