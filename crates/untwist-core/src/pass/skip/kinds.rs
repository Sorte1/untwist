use std::cell::RefCell;
use std::hash::{Hash, Hasher};

use rustc_hash::FxHasher;

use super::super::interest::{ExpressionKind, StatementKind, EXPRESSION_KINDS, STATEMENT_KINDS};
use super::KindSet;

struct Generations {
    all: u64,
    bindings: u64,
    expressions: [u64; EXPRESSION_KINDS],
    statements: [u64; STATEMENT_KINDS],
}

thread_local! {
    static GENERATIONS: RefCell<Generations> = const {
        RefCell::new(Generations {
            all: 0,
            bindings: 0,
            expressions: [0; EXPRESSION_KINDS],
            statements: [0; STATEMENT_KINDS],
        })
    };
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NodeKind {
    Expression(ExpressionKind),
    Statement(StatementKind),
}

pub(crate) fn bump_all() {
    GENERATIONS.with(|generations| {
        let mut generations = generations.borrow_mut();
        generations.all = generations.all.wrapping_add(1);
    });
}

pub(crate) fn bump_bindings() {
    GENERATIONS.with(|generations| {
        let mut generations = generations.borrow_mut();
        generations.bindings = generations.bindings.wrapping_add(1);
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn bump_kinds(kinds: impl Iterator<Item = NodeKind>) {
    GENERATIONS.with(|generations| {
        let mut generations = generations.borrow_mut();
        for kind in kinds {
            let slot = match kind {
                NodeKind::Expression(kind) => generations.expressions.get_mut(kind.index()),
                NodeKind::Statement(kind) => generations.statements.get_mut(kind.index()),
            };
            if let Some(slot) = slot {
                *slot = slot.wrapping_add(1);
            }
        }
    });
}

pub fn expression_generation(kind: ExpressionKind) -> u64 {
    GENERATIONS.with(|generations| {
        let generations = generations.borrow();
        generations.expressions[kind.index()].wrapping_add(generations.all)
    })
}

pub fn statement_generation(kind: StatementKind) -> u64 {
    GENERATIONS.with(|generations| {
        let generations = generations.borrow();
        generations.statements[kind.index()].wrapping_add(generations.all)
    })
}

pub(crate) fn generation_of(kinds: KindSet) -> u64 {
    GENERATIONS.with(|generations| {
        let generations = generations.borrow();
        let mut hasher = FxHasher::default();
        (generations.all, generations.bindings).hash(&mut hasher);
        for (index, generation) in generations.expressions.iter().enumerate() {
            if kinds.expressions.includes_index(index) {
                (index, generation).hash(&mut hasher);
            }
        }
        for (index, generation) in generations.statements.iter().enumerate() {
            if kinds.statements.includes_index(index) {
                (EXPRESSION_KINDS + index, generation).hash(&mut hasher);
            }
        }
        hasher.finish()
    })
}
