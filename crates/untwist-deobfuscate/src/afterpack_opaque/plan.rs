use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_eval::fold::Const;

use super::prelude::Prelude;
use super::uses::Uses;

pub(super) struct Plan {
    pub(super) reads: Vec<(Span, Const)>,
    pub(super) removed: FxHashSet<Span>,
    pub(super) callees: FxHashSet<Span>,
}

fn literal(value: &Const) -> bool {
    matches!(value, Const::Num(number) if number.is_finite())
}

pub(super) fn foldable(
    preludes: &[Prelude],
    uses: &Uses,
    with_late: bool,
) -> FxHashMap<SymbolId, Const> {
    preludes
        .iter()
        .filter(|prelude| with_late || prelude.late.is_none())
        .flat_map(|prelude| prelude.values.iter())
        .filter(|(symbol, value)| literal(value) && !uses.stray.contains(*symbol))
        .map(|(symbol, value)| (*symbol, value.clone()))
        .collect()
}

fn kept_readers<'u>(
    uses: &'u Uses,
    removable: &'u FxHashSet<SymbolId>,
    preludes: &'u [Prelude],
    owners: &'u FxHashMap<SymbolId, usize>,
) -> impl Iterator<Item = SymbolId> + 'u {
    uses.reads.iter().filter_map(move |(symbol, reads)| {
        let pieces = &preludes[*owners.get(symbol)?].pieces;
        reads
            .iter()
            .filter_map(|read| read.piece)
            .any(|index| !removable.contains(&pieces[index].defines))
            .then_some(*symbol)
    })
}

fn removable(
    folded: &FxHashMap<SymbolId, Const>,
    uses: &Uses,
    preludes: &[Prelude],
    owners: &FxHashMap<SymbolId, usize>,
) -> FxHashSet<SymbolId> {
    let mut removable: FxHashSet<SymbolId> = folded
        .keys()
        .copied()
        .filter(|symbol| {
            !uses
                .reads
                .get(symbol)
                .is_some_and(|reads| reads.iter().any(|read| read.printed))
        })
        .collect();
    loop {
        let doomed: Vec<SymbolId> = kept_readers(uses, &removable, preludes, owners)
            .filter(|symbol| removable.contains(symbol))
            .collect();
        if doomed.is_empty() {
            return removable;
        }
        for symbol in doomed {
            removable.remove(&symbol);
        }
    }
}

pub(super) fn plan(
    preludes: &[Prelude],
    uses: &Uses,
    owners: &FxHashMap<SymbolId, usize>,
    folded: FxHashMap<SymbolId, Const>,
) -> Plan {
    let removable = removable(&folded, uses, preludes, owners);
    let reads = uses
        .reads
        .iter()
        .filter_map(|(symbol, reads)| Some((folded.get(symbol)?, reads)))
        .flat_map(|(value, reads)| {
            reads
                .iter()
                .filter(|read| read.piece.is_none() && !read.printed)
                .map(|read| (read.span, value.clone()))
        })
        .collect();
    let removed = preludes
        .iter()
        .flat_map(|prelude| prelude.pieces.iter())
        .filter(|piece| removable.contains(&piece.defines))
        .map(|piece| piece.span)
        .collect();
    Plan {
        reads,
        removed,
        callees: FxHashSet::default(),
    }
}
