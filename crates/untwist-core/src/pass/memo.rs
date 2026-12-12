use std::any::Any;
use std::cell::{Cell, RefCell};

use oxc_ast::ast::Program;

use super::settled;

mod audit;

#[cfg(feature = "test-hooks")]
pub use audit::stale_memo_keys_for_tests;
pub use audit::{audit_memos_for_tests, auditing};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    scope: u64,
    program: usize,
    text: usize,
    len: usize,
    edits: u64,
    reported: u64,
}

struct Entry {
    kind: &'static str,
    key: Key,
    printed: Option<u64>,
    value: Box<dyn Any>,
}

thread_local! {
    static REPORTED: Cell<u64> = const { Cell::new(0) };
    static NEXT: Cell<u64> = const { Cell::new(0) };
    static SCOPES: RefCell<Vec<(u64, usize)>> = const { RefCell::new(Vec::new()) };
    static ENTRIES: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
}

#[cfg(feature = "test-hooks")]
thread_local! {
    static HITS: Cell<u64> = const { Cell::new(0) };
}

#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn hits_for_tests() -> u64 {
    HITS.with(Cell::get)
}

pub struct MemoScope {
    id: u64,
}

impl Drop for MemoScope {
    fn drop(&mut self) {
        SCOPES.with(|scopes| retain_or_release(&mut scopes.borrow_mut(), |(id, _)| *id != self.id));
        ENTRIES.with(|entries| {
            retain_or_release(&mut entries.borrow_mut(), |entry| {
                entry.key.scope != self.id
            })
        });
    }
}

fn retain_or_release<T>(held: &mut Vec<T>, keep: impl FnMut(&T) -> bool) {
    held.retain(keep);
    if held.is_empty() {
        *held = Vec::new();
    }
}

pub enum Recall<T> {
    Bypass,
    Miss(Key),
    Hit(T),
}

fn address(program: &Program<'_>) -> usize {
    std::ptr::from_ref(program).addr()
}

pub fn open(program: &Program<'_>) -> MemoScope {
    let id = NEXT.with(|next| {
        let id = next.get();
        next.set(id.wrapping_add(1));
        id
    });
    SCOPES.with(|scopes| scopes.borrow_mut().push((id, address(program))));
    MemoScope { id }
}

pub(crate) fn reported() {
    REPORTED.with(|reported| reported.set(reported.get().wrapping_add(1)));
}

fn key_of(program: &Program<'_>) -> Option<Key> {
    let at = address(program);
    let scope = SCOPES.with(|scopes| {
        scopes
            .borrow()
            .iter()
            .rev()
            .find(|(_, held)| *held == at)
            .map(|(id, _)| *id)
    })?;
    let (edits, reported) = audit::generations(settled::edits(), REPORTED.with(Cell::get));
    Some(Key {
        scope,
        program: at,
        text: program.source_text.as_ptr().addr(),
        len: program.source_text.len(),
        edits,
        reported,
    })
}

pub fn current(program: &Program<'_>) -> Option<Key> {
    key_of(program)
}

pub fn after_traversal(program: &Program<'_>) -> Option<Key> {
    key_of(program).map(|key| Key {
        edits: key.edits.wrapping_add(1),
        ..key
    })
}

pub fn recall<T: Any + Clone>(kind: &'static str, program: &Program<'_>) -> Recall<T> {
    let Some(key) = key_of(program) else {
        return Recall::Bypass;
    };
    let held = ENTRIES.with(|entries| {
        entries
            .borrow()
            .iter()
            .find(|entry| entry.kind == kind && entry.key == key)
            .and_then(|entry| Some((entry.printed, entry.value.downcast_ref::<T>()?.clone())))
    });
    match held {
        Some((printed, value)) => {
            #[cfg(feature = "test-hooks")]
            HITS.with(|hits| hits.set(hits.get() + 1));
            audit::unchanged(kind, printed, program);
            Recall::Hit(value)
        }
        None => Recall::Miss(key),
    }
}

pub fn keep<T: Any>(kind: &'static str, key: Key, program: &Program<'_>, value: T) {
    let entry = Entry {
        kind,
        key,
        printed: audit::printed(program),
        value: Box::new(value),
    };
    ENTRIES.with(|entries| {
        let mut entries = entries.borrow_mut();
        entries.retain(|held| held.kind != kind || held.key.scope != key.scope);
        entries.push(entry);
    });
}

pub fn remembered<T: Any + Clone + PartialEq>(
    kind: &'static str,
    program: &Program<'_>,
    compute: impl Fn() -> T,
) -> T {
    match recall::<T>(kind, program) {
        Recall::Bypass => compute(),
        Recall::Miss(key) => {
            let value = compute();
            keep(kind, key, program, value.clone());
            value
        }
        Recall::Hit(value) => {
            if auditing() {
                check(kind, value == compute());
            }
            value
        }
    }
}

pub fn check(kind: &'static str, same: bool) {
    if !same {
        audit::violation(format!(
            "memo audit: {kind} recalled a value that a fresh computation does not give"
        ));
    }
}

#[cfg(test)]
mod tests;
