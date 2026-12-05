use std::cell::Cell;

use oxc_ast::ast::*;
use oxc_span::GetSpan;
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::scope::ScopeId;
use rustc_hash::FxHashMap;
use untwist_core::semantic::build_scoping;

use super::{statement_name, Leading, Part, Plan, Shape};
use crate::rollup::scan::{scan, Context};
use crate::rollup::wrappers;

const MIN_STATEMENTS: usize = 2;
const WRAPPER_PERCENT: u64 = 80;
const MAX_DEPTH: usize = 8;

struct Body<'k, 'a> {
    items: &'k [Statement<'a>],
    scope: Option<(&'k Cell<Option<ScopeId>>, bool)>,
}

fn unwrapped<'k, 'a>(expr: &'k Expression<'a>) -> &'k Expression<'a> {
    match expr.without_parentheses() {
        Expression::UnaryExpression(unary)
            if matches!(
                unary.operator,
                UnaryOperator::LogicalNot | UnaryOperator::Void
            ) =>
        {
            unwrapped(&unary.argument)
        }
        other => other,
    }
}

fn called_body<'k, 'a>(callee: &'k Expression<'a>) -> Option<Body<'k, 'a>> {
    match callee.without_parentheses() {
        Expression::FunctionExpression(function) => Some(Body {
            items: &function.body.as_deref()?.statements,
            scope: Some((&function.scope_id, false)),
        }),
        Expression::ArrowFunctionExpression(arrow) => {
            let ArrowFunctionBody::FunctionBody(body) = &arrow.body else {
                return None;
            };
            Some(Body {
                items: &body.statements,
                scope: Some((&arrow.scope_id, true)),
            })
        }
        Expression::StaticMemberExpression(member)
            if matches!(member.property.name.as_str(), "call" | "apply") =>
        {
            called_body(&member.object)
        }
        _ => None,
    }
}

fn wrapped<'k, 'a>(statement: &'k Statement<'a>) -> Option<Body<'k, 'a>> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::CallExpression(call) = unwrapped(&statement.expression) else {
        return None;
    };
    called_body(&call.callee)
}

fn extent(items: &[Statement<'_>]) -> u64 {
    match (items.first(), items.last()) {
        (Some(first), Some(last)) => u64::from(last.span().end.saturating_sub(first.span().start)),
        _ => 0,
    }
}

fn body<'k, 'a>(program: &'k Program<'a>) -> Body<'k, 'a> {
    let mut found = Body {
        items: &program.body,
        scope: None,
    };
    for _ in 0..MAX_DEPTH {
        let whole = extent(found.items).max(1);
        let biggest = found
            .items
            .iter()
            .max_by_key(|statement| statement.span().size());
        let Some(inner) = biggest.and_then(wrapped) else {
            break;
        };
        let size = biggest.map_or(0, |statement| u64::from(statement.span().size()));
        if size * 100 < whole * WRAPPER_PERCENT || inner.items.is_empty() {
            break;
        }
        found = inner;
    }
    found
}

fn stems(program: &Program<'_>, found: &Body<'_, '_>) -> FxHashMap<u32, String> {
    let semantics = build_scoping(program);
    let scoping = &semantics.scoping;
    let (scope, arrow, module) = match found.scope {
        Some((cell, arrow)) => match cell.get() {
            Some(scope) => (scope, arrow, false),
            None => return FxHashMap::default(),
        },
        None => (
            scoping.root_scope_id(),
            false,
            program.source_type.is_module(),
        ),
    };
    let context = Context {
        scope,
        arrow,
        module,
        enclosing: None,
    };
    let Some(facts) = scan(scoping, found.items, &context) else {
        return FxHashMap::default();
    };
    let mut out = FxHashMap::default();
    for group in wrappers::groups(scoping, found.items, &facts) {
        for member in group.members.iter().chain(group.holder.iter()) {
            out.entry(*member).or_insert_with(|| group.stem.clone());
        }
    }
    out
}

pub(super) fn plan(program: &Program<'_>, leading: &Leading) -> Option<Plan> {
    let found = body(program);
    if found.items.len() < MIN_STATEMENTS {
        return None;
    }
    let stems = stems(program, &found);
    let parts = found
        .items
        .iter()
        .enumerate()
        .filter(|(_, statement)| !matches!(statement, Statement::EmptyStatement(_)))
        .map(|(index, statement)| {
            let stem = stems.get(&(index as u32)).cloned();
            Part {
                start: leading.start(statement.span().start),
                end: statement.span().end,
                id: None,
                name: stem.clone().or_else(|| statement_name(statement)),
                group: stem,
                library: None,
                matched: 0,
            }
        })
        .collect();
    Some(Plan {
        shape: Shape::Statements,
        parts,
    })
}
