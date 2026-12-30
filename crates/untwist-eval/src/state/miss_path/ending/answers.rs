use std::cell::{Cell, RefCell};

use rustc_hash::FxHashMap;

use crate::stack;

pub(super) const DEEPEST: usize = 256;
const MOST_STEPS: usize = 1 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Question<'a> {
    Name(usize, &'a str),
    Param(usize, usize),
    Returned(usize),
}

#[derive(Default)]
pub(super) struct Answers<'a> {
    proven: RefCell<FxHashMap<Question<'a>, bool>>,
    steps: Cell<usize>,
    depth: Cell<usize>,
}

impl<'a> Answers<'a> {
    pub(super) fn once(&self, question: Question<'a>, prove: impl FnOnce() -> bool) -> bool {
        let known = self.proven.borrow().get(&question).copied();
        if let Some(answer) = known {
            return answer;
        }
        self.proven.borrow_mut().insert(question, false);
        let answer = prove();
        self.proven.borrow_mut().insert(question, answer);
        answer
    }

    pub(super) fn spend(&self, steps: usize) -> bool {
        let spent = self.steps.get().saturating_add(steps);
        self.steps.set(spent);
        spent <= MOST_STEPS
    }

    pub(super) fn deeper(&self, prove: impl FnOnce() -> bool) -> bool {
        let depth = self.depth.get();
        if depth >= DEEPEST || !self.spend(1) {
            return false;
        }
        self.depth.set(depth + 1);
        let answer = stack::maybe_grow(prove);
        self.depth.set(depth);
        answer
    }
}
