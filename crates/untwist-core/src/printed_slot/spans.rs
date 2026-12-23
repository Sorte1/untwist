use oxc_allocator::GetAddress;
use oxc_ast::ast::*;
use oxc_ast::AstKind;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use rustc_hash::{FxHashMap, FxHashSet};

use super::above::Parent;
use super::{in_computed_key, walk_up, Slot};
use crate::ast_util::respan::SYNTHETIC_BASE;

struct Quoted<'a, 's> {
    scoping: &'s Scoping,
    texts: FxHashMap<Span, bool>,
    targets: Vec<Span>,
    parents: Vec<AstKind<'a>>,
    found: FxHashSet<Span>,
}

impl<'a> Quoted<'a, '_> {
    fn holds_target(&self, span: Span) -> bool {
        if span.start >= SYNTHETIC_BASE {
            return true;
        }
        let first = self
            .targets
            .partition_point(|target| target.start < span.start);
        self.targets
            .get(first)
            .is_some_and(|target| target.start >= SYNTHETIC_BASE || target.end <= span.end)
    }

    fn above<'k>(&'k self, it: &Expression<'a>) -> impl Iterator<Item = Parent<'a>> + 'k {
        let mut child = it.address();
        self.parents.iter().rev().map(move |kind| {
            let parent = Parent { kind: *kind, child };
            child = kind.address();
            parent
        })
    }

    fn quotes(&self, it: &Expression<'a>, text: bool) -> bool {
        !in_computed_key(self.above(it))
            && walk_up(self.above(it), self.scoping, text, true) != Slot::Plain
    }
}

impl<'a> Visit<'a> for Quoted<'a, '_> {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        self.parents.push(kind);
    }

    fn leave_node(&mut self, _kind: AstKind<'a>) {
        self.parents.pop();
    }

    fn visit_statement(&mut self, it: &Statement<'a>) {
        if self.holds_target(it.span()) {
            walk::walk_statement(self, it);
        }
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        let span = it.span();
        if let Some(text) = self.texts.get(&span).copied() {
            if self.quotes(it, text) {
                self.found.insert(span);
            }
        }
        if self.holds_target(span) {
            walk::walk_expression(self, it);
        }
    }
}

pub fn quoted_reads(
    program: &Program<'_>,
    scoping: &Scoping,
    texts: FxHashMap<Span, bool>,
) -> FxHashSet<Span> {
    if texts.is_empty() {
        return FxHashSet::default();
    }
    let mut targets: Vec<Span> = texts.keys().copied().collect();
    targets.sort_unstable_by_key(|span| (span.start, span.end));
    let mut quoted = Quoted {
        scoping,
        texts,
        targets,
        parents: Vec::new(),
        found: FxHashSet::default(),
    };
    quoted.visit_program(program);
    quoted.found
}
