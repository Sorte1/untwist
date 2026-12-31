use std::cell::{Cell, RefCell};

use rustc_hash::FxHashMap;

use super::super::mixed::MixedShape;
use super::{Frame, ACTIVE_SHAPE};
use crate::value::{PropKey, Value};

thread_local! {
    static WATCHING: Cell<bool> = const { Cell::new(false) };
    static STATE_IS_TEXT: RefCell<FxHashMap<usize, bool>> = RefCell::new(FxHashMap::default());
}

pub(super) fn watch(watching: bool) {
    WATCHING.with(|cell| cell.set(watching));
    STATE_IS_TEXT.with(|states| states.borrow_mut().clear());
}

fn is_watching() -> bool {
    WATCHING.with(Cell::get)
}

fn with_mixed<R>(decoder: usize, judge: impl FnOnce(&MixedShape) -> R) -> Option<R> {
    ACTIVE_SHAPE.with(|shape| {
        let shape = shape.borrow();
        let found = shape.mixed.iter().find(|mixed| mixed.owner == decoder);
        found.map(judge)
    })
}

fn state_is_text(decoder: usize) -> bool {
    STATE_IS_TEXT.with(|states| states.borrow().get(&decoder) == Some(&true))
}

pub(super) fn is_breached_by(frame: &Frame) -> bool {
    is_watching() && with_mixed(frame.decoder, |_| ()).is_some() && !state_is_text(frame.decoder)
}

pub(super) fn is_unwatched(owner: usize, key: &PropKey) -> bool {
    is_watching() && with_mixed(owner, |mixed| mixed.unwatched.contains(key)).unwrap_or(false)
}

pub(super) fn is_a_flag(owner: usize, key: &PropKey, value: &Value<'_>) -> bool {
    matches!(value, Value::Bool(true))
        && is_watching()
        && with_mixed(owner, |mixed| mixed.flagged_memo.as_ref() == Some(key)) == Some(true)
}

pub(super) fn note_state(owner: usize, key: &PropKey, value: &Value<'_>) {
    if is_watching() && with_mixed(owner, |mixed| &mixed.state == key) == Some(true) {
        let is_text = matches!(value, Value::Str(_));
        STATE_IS_TEXT.with(|states| states.borrow_mut().insert(owner, is_text));
    }
}
