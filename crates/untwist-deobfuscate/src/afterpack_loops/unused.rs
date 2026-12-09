use oxc_allocator::{TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk, walk_mut, Visit, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::Cx;

use crate::bindings::resolved_symbol;

struct Count<'s> {
    scoping: &'s Scoping,
    candidates: &'s FxHashMap<SymbolId, Span>,
    skipped: &'s FxHashSet<Span>,
    used: FxHashSet<SymbolId>,
}

impl<'a> Visit<'a> for Count<'_> {
    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if !self.skipped.contains(&it.span) {
            walk::walk_variable_declarator(self, it);
        }
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if let Some(symbol) = resolved_symbol(it, self.scoping) {
            if self.candidates.contains_key(&symbol) {
                self.used.insert(symbol);
            }
        }
    }
}

pub(super) fn unused(
    program: &Program<'_>,
    scoping: &Scoping,
    candidates: &FxHashMap<SymbolId, Span>,
) -> FxHashSet<Span> {
    let mut removed: FxHashSet<Span> = FxHashSet::default();
    loop {
        let mut count = Count {
            scoping,
            candidates,
            skipped: &removed,
            used: FxHashSet::default(),
        };
        count.visit_program(program);
        let next: FxHashSet<Span> = candidates
            .iter()
            .filter(|(symbol, _)| !count.used.contains(symbol))
            .map(|(_, span)| *span)
            .collect();
        if next.len() == removed.len() {
            return removed;
        }
        removed = next;
    }
}

pub(super) struct Drop<'c, 'a, 'x> {
    pub(super) cx: &'c Cx<'a, 'x>,
    pub(super) spans: FxHashSet<Span>,
    pub(super) changes: usize,
}

impl<'a> VisitMut<'a> for Drop<'_, 'a, '_> {
    fn visit_statements(&mut self, it: &mut AVec<'a, Statement<'a>>) {
        let touched = it.iter().any(|statement| {
            matches!(statement, Statement::VariableDeclaration(declaration)
                if declaration.declarations.iter().any(|d| self.spans.contains(&d.span)))
        });
        if touched {
            let taken = it.take_in(self.cx);
            for mut statement in taken {
                if let Statement::VariableDeclaration(declaration) = &mut statement {
                    let before = declaration.declarations.len();
                    let spans = &self.spans;
                    declaration
                        .declarations
                        .retain(|d| !spans.contains(&d.span));
                    self.changes += before - declaration.declarations.len();
                    if declaration.declarations.is_empty() {
                        continue;
                    }
                }
                it.push(statement);
            }
        }
        walk_mut::walk_statements(self, it);
    }
}
