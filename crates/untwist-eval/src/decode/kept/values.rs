use std::collections::hash_map::Entry;
use std::rc::Rc;

use rustc_hash::FxHashMap;

use super::super::Decoded;
use crate::heap::{reserve_lenient, HeapLedger};
use crate::value::JsString;

enum Kept {
    Plain(Decoded),
    Text(Text),
}

struct Text {
    units: Box<[u16]>,
    bytes: u64,
}

#[derive(PartialEq, Eq, Hash)]
enum Seen {
    Text(usize),
    Plain(u8, u64),
}

fn seen(value: &Decoded) -> Seen {
    match value {
        Decoded::Str(text) => Seen::Text(text.identity()),
        Decoded::Undefined => Seen::Plain(0, 0),
        Decoded::Null => Seen::Plain(1, 0),
        Decoded::Bool(flag) => Seen::Plain(2, u64::from(*flag)),
        Decoded::Num(number) => Seen::Plain(3, number.to_bits()),
        Decoded::Object => Seen::Plain(4, 0),
    }
}

fn kept(value: &Decoded) -> Kept {
    match value {
        Decoded::Str(text) => Kept::Text(Text {
            units: text.units().into(),
            bytes: text.charged_bytes(),
        }),
        other => Kept::Plain(other.clone()),
    }
}

pub(super) struct KeptValues {
    slots: Vec<u32>,
    kept: Vec<Kept>,
}

fn is_held(value: &Decoded, ledger: Option<&Rc<HeapLedger>>) -> bool {
    let Decoded::Str(text) = value else {
        return true;
    };
    text.charged_bytes() == 0 || ledger.is_some_and(|ledger| text.is_charged_on(ledger))
}

impl KeptValues {
    pub(super) fn of(values: &[Option<Decoded>], ledger: Option<&Rc<HeapLedger>>) -> Option<Self> {
        let mut indices: FxHashMap<Seen, u32> = FxHashMap::default();
        let mut kept_values = Vec::new();
        let mut slots = Vec::with_capacity(values.len());
        for value in values {
            let value = value.as_ref().filter(|value| is_held(value, ledger))?;
            let index = match indices.entry(seen(value)) {
                Entry::Occupied(known) => *known.get(),
                Entry::Vacant(fresh) => {
                    let index = u32::try_from(kept_values.len()).ok()?;
                    kept_values.push(kept(value));
                    *fresh.insert(index)
                }
            };
            slots.push(index);
        }
        Some(Self {
            slots,
            kept: kept_values,
        })
    }

    pub(super) fn charged_bytes(&self) -> u64 {
        self.kept
            .iter()
            .map(|kept| match kept {
                Kept::Text(text) => text.bytes,
                Kept::Plain(_) => 0,
            })
            .sum()
    }

    pub(super) fn held_bytes(&self) -> u64 {
        self.kept
            .iter()
            .map(|kept| match kept {
                Kept::Text(text) => (text.units.len() as u64).saturating_mul(2),
                Kept::Plain(_) => 0,
            })
            .sum()
    }

    pub(super) fn charged(self, ledger: Option<&Rc<HeapLedger>>) -> Vec<Option<Decoded>> {
        let values: Vec<Decoded> = self
            .kept
            .into_iter()
            .map(|kept| match kept {
                Kept::Plain(value) => value,
                Kept::Text(text) => {
                    let charge = ledger
                        .filter(|_| text.bytes > 0)
                        .map(|ledger| reserve_lenient(ledger, text.bytes));
                    Decoded::Str(JsString::charged(text.units.into_vec(), charge))
                }
            })
            .collect();
        self.slots
            .iter()
            .map(|index| values.get(*index as usize).cloned())
            .collect()
    }
}
