use std::cell::RefCell;

use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use rustc_hash::FxHashMap;

use crate::text;

const BASE: &str = "untwist_use";

#[derive(Clone, Default)]
struct Ledger {
    placed: u32,
    dropped: FxHashMap<u32, u32>,
    failed: bool,
    holds_a_write: bool,
}

#[derive(Default)]
struct State {
    name: Option<String>,
    forbidden: bool,
    forbids_writes: bool,
    current: Ledger,
    opened: Ledger,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn unused_name(sources: &[&str]) -> String {
    let mut name = BASE.to_string();
    let mut suffix = 0u32;
    while sources.iter().any(|source| text::contains(source, &name)) {
        suffix += 1;
        name = format!("untwist{suffix}_use");
    }
    name
}

pub struct Naming(Option<String>);

impl Naming {
    pub fn enter(name: &str) -> Self {
        Self(STATE.with(|state| state.borrow_mut().name.replace(name.to_string())))
    }
}

impl Drop for Naming {
    fn drop(&mut self) {
        STATE.with(|state| state.borrow_mut().name = self.0.take());
    }
}

pub struct Forbidden(bool);

impl Forbidden {
    pub fn enter() -> Self {
        Self(STATE.with(|state| std::mem::replace(&mut state.borrow_mut().forbidden, true)))
    }
}

impl Drop for Forbidden {
    fn drop(&mut self) {
        STATE.with(|state| state.borrow_mut().forbidden = self.0);
    }
}

pub struct WritesForbidden(bool);

impl WritesForbidden {
    pub fn enter() -> Self {
        Self(STATE.with(|state| std::mem::replace(&mut state.borrow_mut().forbids_writes, true)))
    }
}

impl Drop for WritesForbidden {
    fn drop(&mut self) {
        STATE.with(|state| state.borrow_mut().forbids_writes = self.0);
    }
}

pub fn allows_writes() -> bool {
    STATE.with(|state| !state.borrow().forbids_writes)
}

pub fn write_placed() {
    STATE.with(|state| state.borrow_mut().current.holds_a_write = true);
}

pub fn holds_a_write() -> bool {
    STATE.with(|state| state.borrow().current.holds_a_write)
}

pub fn allowed_name() -> Option<String> {
    STATE.with(|state| {
        let state = state.borrow();
        state.name.clone().filter(|_| !state.forbidden)
    })
}

pub fn place() -> u32 {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let number = state.current.placed;
        state.current.placed += 1;
        number
    })
}

pub fn outstanding() -> bool {
    STATE.with(|state| state.borrow().current.placed > 0)
}

impl State {
    fn shows_in(&self, text: &str) -> bool {
        self.name
            .as_ref()
            .map_or(self.current.placed > 0, |name| text::contains(text, name))
    }
}

pub fn shown_in(text: &str) -> bool {
    STATE.with(|state| state.borrow().shows_in(text))
}

pub fn fail() {
    STATE.with(|state| state.borrow_mut().current.failed = true);
}

pub fn round_opened() {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.opened = state.current.clone();
    });
}

pub fn round_discarded() {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.current = std::mem::take(&mut state.opened);
    });
}

pub fn forget() {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.current = Ledger::default();
        state.opened = Ledger::default();
    });
}

pub fn unsettled(texts: &[&str]) -> bool {
    STATE.with(|state| {
        let state = state.borrow();
        let ledger = &state.current;
        let undropped = (0..ledger.placed).any(|number| ledger.dropped.get(&number) != Some(&1));
        (ledger.placed > 0 && ledger.failed)
            || undropped
            || texts.iter().any(|text| state.shows_in(text))
    })
}

struct Marks<'n> {
    name: &'n str,
    numbers: Vec<Option<u32>>,
}

fn number_of(call: &CallExpression<'_>) -> Option<u32> {
    let [Argument::NumericLiteral(number)] = call.arguments.as_slice() else {
        return None;
    };
    format!("{}", number.value).parse().ok()
}

impl<'a> VisitJs<'a> for Marks<'_> {
    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        match &it.callee {
            Expression::Identifier(callee) if callee.name == self.name => {
                self.numbers.push(number_of(it));
            }
            _ => walk_js::walk_call_expression(self, it),
        }
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if it.name == self.name {
            self.numbers.push(None);
        }
    }
}

fn numbers_in(walk: impl FnOnce(&mut Marks<'_>)) -> Vec<Option<u32>> {
    if !outstanding() {
        return Vec::new();
    }
    let Some(name) = STATE.with(|state| state.borrow().name.clone()) else {
        return vec![None];
    };
    let mut marks = Marks {
        name: &name,
        numbers: Vec::new(),
    };
    walk(&mut marks);
    marks.numbers
}

fn settle_dropped(numbers: Vec<Option<u32>>) {
    STATE.with(|state| {
        let ledger = &mut state.borrow_mut().current;
        for number in numbers {
            match number {
                Some(number) => *ledger.dropped.entry(number).or_default() += 1,
                None => ledger.failed = true,
            }
        }
    });
}

#[derive(Default)]
pub struct Held(Vec<Option<u32>>);

impl Held {
    pub fn in_statement(statement: Option<&Statement<'_>>) -> Self {
        statement.map_or_else(Self::default, |statement| {
            Self(numbers_in(|marks| marks.visit_statement(statement)))
        })
    }

    pub fn in_expression(expression: &Expression<'_>) -> Self {
        Self(numbers_in(|marks| marks.visit_expression(expression)))
    }

    pub fn dropped_as_dead(self) {
        settle_dropped(self.0);
    }
}

pub fn removed_unproven(statement: &Statement<'_>) {
    if !numbers_in(|marks| marks.visit_statement(statement)).is_empty() {
        fail();
    }
}

pub fn check_copies(program: &Program<'_>) {
    let numbers = numbers_in(|marks| marks.visit_program(program));
    let mut seen: FxHashMap<u32, u32> = FxHashMap::default();
    for number in numbers {
        let Some(number) = number else {
            fail();
            return;
        };
        *seen.entry(number).or_default() += 1;
    }
    STATE.with(|state| {
        let ledger = &mut state.borrow_mut().current;
        ledger.failed |= seen
            .iter()
            .any(|(number, count)| *count > 1 || ledger.dropped.contains_key(number));
    });
}

#[cfg(test)]
mod tests;
