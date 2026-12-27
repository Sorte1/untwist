use std::cell::{Cell, RefCell};

use oxc_span::Span;
use rustc_hash::FxHashMap;

use super::super::mixed::MixedShape;
use super::{Frame, ACTIVE_SHAPE, FRAME_STACK};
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
    is_watching()
        && with_mixed(frame.decoder, |mixed| {
            let mut gates = mixed.every_call.iter();
            !gates.all(|gate| frame.entered.contains(gate)) || !state_is_text(frame.decoder)
        })
        .unwrap_or(false)
}

fn is_open(decoder: usize) -> bool {
    FRAME_STACK.with(|stack| stack.borrow().iter().any(|frame| frame.decoder == decoder))
}

pub(super) fn is_reentered(decoder: usize) -> bool {
    is_watching() && is_open(decoder) && with_mixed(decoder, |_| ()).is_some()
}

pub(super) fn note_gate(span: Span) {
    if !is_watching() {
        return;
    }
    FRAME_STACK.with(|stack| {
        if let Some(frame) = stack.borrow_mut().last_mut() {
            frame.entered.push(span);
        }
    });
}

pub(super) fn is_unwatched(owner: usize, key: &PropKey) -> bool {
    is_watching() && with_mixed(owner, |mixed| mixed.unwatched.contains(key)).unwrap_or(false)
}

pub(super) fn note_state(owner: usize, key: &PropKey, value: &Value<'_>) {
    if is_watching() && with_mixed(owner, |mixed| &mixed.state == key) == Some(true) {
        let is_text = matches!(value, Value::Str(_));
        STATE_IS_TEXT.with(|states| states.borrow_mut().insert(owner, is_text));
    }
}
