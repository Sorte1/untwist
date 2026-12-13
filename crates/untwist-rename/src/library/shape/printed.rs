use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    Memory,
    Printed,
    Unprintable,
}

thread_local! {
    static READING: Cell<Reading> = const { Cell::new(Reading::Memory) };
}

struct Restore(Reading);

impl Drop for Restore {
    fn drop(&mut self) {
        READING.with(|reading| reading.set(self.0));
    }
}

pub fn as_printed<R>(shape: impl FnOnce() -> R) -> Option<R> {
    let restore = Restore(READING.with(|reading| reading.replace(Reading::Printed)));
    let shaped = shape();
    let read = READING.with(Cell::get);
    drop(restore);
    (read == Reading::Printed).then_some(shaped)
}

fn printed() -> bool {
    READING.with(Cell::get) != Reading::Memory
}

pub(super) fn reshaped(value: f64) -> bool {
    printed() && (value.is_sign_negative() || !value.is_finite())
}

pub(super) fn negated(value: f64) -> bool {
    printed() && value.is_sign_negative() && value.is_finite()
}

pub(super) fn named(value: f64) -> bool {
    printed() && !value.is_finite()
}

pub(super) fn signed_big_int(value: &str) -> bool {
    printed() && value.starts_with('-')
}

pub(super) fn unprintable() {
    READING.with(|reading| reading.set(Reading::Unprintable));
}
