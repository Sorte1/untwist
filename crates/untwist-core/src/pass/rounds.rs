use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;

use super::Note;

#[cfg(not(target_arch = "wasm32"))]
const AUDIT_VAR: &str = "UNTWIST_ROUND_AUDIT";

const FROM_ENV: u8 = 0;
const FORCED_ON: u8 = 1;
const FORCED_OFF: u8 = 2;

static FORCED: AtomicU8 = AtomicU8::new(FROM_ENV);
static ANSWERED: AtomicU64 = AtomicU64::new(0);

#[cfg(not(target_arch = "wasm32"))]
fn from_env() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var(AUDIT_VAR).is_ok_and(|value| !value.is_empty() && value != "0")
    })
}

#[cfg(target_arch = "wasm32")]
fn from_env() -> bool {
    false
}

#[cfg(target_arch = "wasm32")]
pub fn auditing_rounds() -> bool {
    false
}

#[cfg(not(target_arch = "wasm32"))]
pub fn auditing_rounds() -> bool {
    match FORCED.load(Ordering::Relaxed) {
        FORCED_ON => true,
        FORCED_OFF => false,
        _ => from_env(),
    }
}

pub fn round_violation(message: String) -> ! {
    if FORCED.load(Ordering::SeqCst) == FROM_ENV && from_env() {
        eprintln!("{message}");
        std::process::abort();
    }
    panic!("{message}");
}

#[doc(hidden)]
pub fn audit_rounds_for_tests(on: bool) {
    let forced = if on { FORCED_ON } else { FORCED_OFF };
    FORCED.store(forced, Ordering::SeqCst);
}

#[doc(hidden)]
pub fn answered_rounds_for_tests() -> u64 {
    ANSWERED.load(Ordering::Relaxed)
}

pub(crate) fn count_answer() {
    ANSWERED.fetch_add(1, Ordering::Relaxed);
}

pub(crate) fn splice(previous: Vec<Note>, inserts: Vec<(usize, Note)>) -> Option<Vec<Note>> {
    let len = previous.len();
    let ordered = inserts.windows(2).all(|pair| pair[0].0 <= pair[1].0);
    if !ordered || inserts.last().is_some_and(|(at, _)| *at > len) {
        return None;
    }
    let mut out = Vec::with_capacity(len + inserts.len());
    let mut pending = inserts.into_iter().peekable();
    for (at, note) in previous.into_iter().enumerate() {
        while let Some((_, inserted)) = pending.next_if(|(slot, _)| *slot <= at) {
            out.push(inserted);
        }
        out.push(note);
    }
    out.extend(pending.map(|(_, note)| note));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pass::NoteKind;

    fn note(message: &str) -> Note {
        Note {
            pass: "p",
            kind: NoteKind::Refusal,
            message: message.to_string(),
            span: None,
        }
    }

    #[test]
    fn splice_inserts_each_note_before_the_note_it_preceded() {
        let previous = vec![note("a"), note("b"), note("c")];
        let inserts = vec![
            (0, note("x")),
            (2, note("y")),
            (2, note("z")),
            (3, note("w")),
        ];
        let spliced = splice(previous, inserts).unwrap();
        let messages: Vec<&str> = spliced.iter().map(|n| n.message.as_str()).collect();
        assert_eq!(messages, ["x", "a", "b", "y", "z", "c", "w"]);
    }

    #[test]
    fn splice_refuses_a_position_past_the_end_or_out_of_order() {
        assert!(splice(vec![note("a")], vec![(2, note("x"))]).is_none());
        assert!(splice(vec![note("a")], vec![(1, note("x")), (0, note("y"))]).is_none());
    }
}
