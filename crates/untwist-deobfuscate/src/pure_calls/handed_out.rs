use std::cell::LazyCell;

use oxc_ast::ast::Program;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::semantic::builtins::{proven_unpatched_in_every_input, Reliance};
use untwist_core::semantic::{first_input_naming, is_shared_global};

use super::eval::lacks_a_key;
use super::plan::{inside, kept_nests, only_called_and_folded, Screened};
use super::scan::Declared;
use super::uses::Uses;

const ALL_DATA: Reliance = Reliance {
    roots: &["Object", "Array"],
    members: &[],
};

pub(super) fn kept_past_hand_outs<'p>(
    (all, parents): (&[Span], &FxHashMap<Span, Span>),
    (screened, observed): (&mut Screened<'_, '_>, &FxHashSet<SymbolId>),
    (declared, found): (&Declared<'p>, &Uses),
    (program, scoping): (&Program<'p>, &Scoping),
) -> FxHashSet<Span> {
    let is_unpatched =
        LazyCell::new(|| proven_unpatched_in_every_input(program, scoping, &ALL_DATA));
    loop {
        let kept = kept_nests(all, screened, parents);
        let evaluated: Vec<Span> = only_called_and_folded(screened, found, scoping)
            .iter()
            .filter(|candidate| !observed.contains(&candidate.func.symbol))
            .filter(|candidate| !may_be_called_elsewhere(candidate.func.symbol, scoping))
            .map(|candidate| candidate.func.statement)
            .collect();
        let reached = read_past_their_keys(declared, found, &evaluated);
        let refused: FxHashSet<SymbolId> = screened
            .candidates
            .iter()
            .filter(|candidate| {
                candidate
                    .consulted
                    .iter()
                    .any(|symbol| reached.contains(symbol))
            })
            .map(|candidate| candidate.func.symbol)
            .collect();
        let is_refused = screened
            .folds
            .iter()
            .any(|(_, _, symbol)| refused.contains(symbol));
        if !is_refused || *is_unpatched {
            return kept;
        }
        screened
            .folds
            .retain(|(_, _, symbol)| !refused.contains(symbol));
    }
}

fn may_be_called_elsewhere(symbol: SymbolId, scoping: &Scoping) -> bool {
    let name = scoping.symbol_name(symbol);
    scoping.symbol_scope_id(symbol) == scoping.root_scope_id()
        && (is_shared_global(name) || first_input_naming([name]).is_some())
}

fn read_past_their_keys(
    declared: &Declared<'_>,
    found: &Uses,
    evaluated: &[Span],
) -> FxHashSet<SymbolId> {
    found
        .keys_read
        .iter()
        .filter(|(symbol, reads)| {
            let keys: FxHashSet<Option<String>> = reads
                .iter()
                .filter(|read| !inside(evaluated, read.object))
                .map(|read| read.key.clone())
                .collect();
            keys.contains(&None)
                || declared
                    .constants
                    .get(symbol)
                    .is_none_or(|constant| lacks_a_key(constant.init, &keys))
        })
        .map(|(symbol, _)| *symbol)
        .collect()
}
