use oxc_allocator::{TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::Cx;

use crate::bindings::resolved_symbol;
use crate::hooked::{Hooks, HooksMut};
use untwist_core::semantic::is_shared_global;

fn used(
    program: &Program<'_>,
    scoping: &Scoping,
    candidates: &FxHashMap<SymbolId, Span>,
    skipped: &FxHashSet<Span>,
) -> FxHashSet<SymbolId> {
    let mut used = FxHashSet::default();
    let mut declarator = |it: &VariableDeclarator<'_>| !skipped.contains(&it.span);
    let mut reference = |it: &IdentifierReference<'_>| {
        if let Some(symbol) = resolved_symbol(it, scoping) {
            if candidates.contains_key(&symbol) {
                used.insert(symbol);
            }
        }
    };
    Hooks {
        declarator: Some(&mut declarator),
        reference: Some(&mut reference),
        ..Hooks::default()
    }
    .visit_program(program);
    used
}

fn shared(symbol: SymbolId, scoping: &Scoping) -> bool {
    scoping.symbol_scope_id(symbol) == scoping.root_scope_id()
        && is_shared_global(scoping.symbol_name(symbol))
}

pub(super) fn unused(
    program: &Program<'_>,
    scoping: &Scoping,
    candidates: &FxHashMap<SymbolId, Span>,
) -> FxHashSet<Span> {
    let mut removed: FxHashSet<Span> = FxHashSet::default();
    loop {
        let used = used(program, scoping, candidates, &removed);
        let next: FxHashSet<Span> = candidates
            .iter()
            .filter(|(symbol, _)| !used.contains(symbol) && !shared(**symbol, scoping))
            .map(|(_, span)| *span)
            .collect();
        if next.len() == removed.len() {
            return removed;
        }
        removed = next;
    }
}

fn dropped<'a>(
    it: &mut AVec<'a, Statement<'a>>,
    spans: &FxHashSet<Span>,
    cx: &Cx<'a, '_>,
) -> usize {
    let touched = it.iter().any(|statement| {
        matches!(statement, Statement::VariableDeclaration(declaration)
            if declaration.declarations.iter().any(|d| spans.contains(&d.span)))
    });
    if !touched {
        return 0;
    }
    let mut changes = 0;
    let taken = it.take_in(cx);
    for mut statement in taken {
        if let Statement::VariableDeclaration(declaration) = &mut statement {
            let before = declaration.declarations.len();
            declaration
                .declarations
                .retain(|d| !spans.contains(&d.span));
            changes += before - declaration.declarations.len();
            if declaration.declarations.is_empty() {
                continue;
            }
        }
        it.push(statement);
    }
    changes
}

pub(super) fn drop<'a>(
    program: &mut Program<'a>,
    cx: &Cx<'a, '_>,
    spans: &FxHashSet<Span>,
) -> usize {
    let mut changes = 0;
    let mut statements = |it: &mut AVec<'a, Statement<'a>>| changes += dropped(it, spans, cx);
    HooksMut {
        statements: Some(&mut statements),
        ..HooksMut::default()
    }
    .visit_program(program);
    changes
}
