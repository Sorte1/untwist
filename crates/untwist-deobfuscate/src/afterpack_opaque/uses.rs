use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use super::prelude::{piece_of, Piece};
use crate::bindings::resolved_symbol;
use crate::error_text::ErrorText;
use untwist_core::semantic::AnnexBWrites;

pub(super) struct Read {
    pub(super) span: Span,
    pub(super) piece: Option<usize>,
    pub(super) printed: bool,
}

#[derive(Default)]
pub(super) struct Uses {
    pub(super) reads: FxHashMap<SymbolId, Vec<Read>>,
    pub(super) stray: FxHashSet<SymbolId>,
}

struct Scan<'s> {
    scoping: &'s Scoping,
    owners: &'s FxHashMap<SymbolId, usize>,
    pieces: &'s [Vec<Piece>],
    uses: Uses,
}

impl Scan<'_> {
    fn symbol(&self, id: &IdentifierReference<'_>) -> Option<(SymbolId, usize)> {
        let symbol = resolved_symbol(id, self.scoping)?;
        Some((symbol, *self.owners.get(&symbol)?))
    }
}

impl<'a> Visit<'a> for Scan<'_> {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let Some((symbol, prelude)) = self.symbol(it) else {
            return;
        };
        if it.span.is_empty() {
            self.uses.stray.insert(symbol);
            return;
        }
        let piece = piece_of(&self.pieces[prelude], it.span);
        let written = it
            .reference_id
            .get()
            .is_some_and(|id| self.scoping.get_reference(id).is_write());
        if written {
            if piece.is_none() {
                self.uses.stray.insert(symbol);
            }
            return;
        }
        self.uses.reads.entry(symbol).or_default().push(Read {
            span: it.span,
            piece,
            printed: false,
        });
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if it.operator == UnaryOperator::Delete {
            if let Expression::Identifier(id) = it.argument.without_parentheses() {
                if let Some((symbol, _)) = self.symbol(id) {
                    self.uses.stray.insert(symbol);
                }
            }
        }
        walk::walk_unary_expression(self, it);
    }
}

impl Uses {
    pub(super) fn mark_printed(&mut self, printed: &ErrorText) {
        for read in self.reads.values_mut().flatten() {
            read.printed = printed.prints(read.span);
        }
    }
}

pub(super) fn scan(
    program: &Program<'_>,
    scoping: &Scoping,
    owners: &FxHashMap<SymbolId, usize>,
    pieces: &[Vec<Piece>],
) -> Uses {
    let mut scan = Scan {
        scoping,
        owners,
        pieces,
        uses: Uses::default(),
    };
    scan.visit_program(program);
    let writes = AnnexBWrites::of(program, scoping);
    scan.uses
        .stray
        .extend(owners.keys().filter(|symbol| writes.may_write(**symbol)));
    scan.uses
}
