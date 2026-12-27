mod facts;
mod opaque;
mod straight;

use oxc_span::Span;
use rustc_hash::FxHashSet;

use crate::decode::DecoderProgram;
use crate::value::{JsString, PropKey};

use super::collect::{Collected, RecognizedGate, Stored};
use super::reset::{find_named, Decoder, NamedReset};
use super::{span_contains, GateShape, MemoShape, Owner, ResetShape};
use facts::Facts;

#[derive(Clone)]
pub struct MixedShape {
    pub owner: usize,
    pub unwatched: Vec<PropKey>,
    pub every_call: Vec<Span>,
    pub state: PropKey,
}

pub(super) struct Mixed {
    pub(super) shape: MixedShape,
    pub(super) gates: Vec<GateShape>,
    pub(super) resets: Vec<ResetShape>,
    pub(super) memos: Vec<MemoShape>,
    pub(super) conditional: Vec<(Span, PropKey)>,
}

pub(super) fn named(key: &str) -> PropKey {
    PropKey::Name(JsString::from_str(key))
}

struct Roles<'c, 'a> {
    facts: Facts<'c, 'a>,
    init: &'c RecognizedGate<'a>,
    once: Vec<&'c RecognizedGate<'a>>,
    reset: NamedReset<'a>,
}

impl<'a> Roles<'_, 'a> {
    fn shares_the_init_flag(&self) -> bool {
        self.reset.tested == self.init.flag_key
    }

    fn is_never_set(&self, key: &str) -> bool {
        self.facts.writes.iter().all(|write| write.key != key)
    }

    fn init_memo(&self) -> Option<&'a str> {
        self.facts
            .writes_in(self.init.region)
            .find(|write| write.stored == Stored::EmptyObject)
            .map(|write| write.key)
    }

    fn is_memo(&self, key: &str) -> bool {
        self.init_memo() == Some(key) || self.reset.memo == key
    }

    fn init_is_known(&self, straight: &[Span]) -> bool {
        let mut objects = 0;
        self.facts.writes_in(self.init.region).all(|write| {
            objects += usize::from(write.stored == Stored::EmptyObject);
            write.stored != Stored::Other && straight.contains(&write.span) && objects <= 1
        }) && self.init.region.end <= self.reset.test.start
    }

    fn once_is_known(&self) -> bool {
        self.once.iter().all(|gate| {
            let mut writes = self.facts.writes_in(gate.region);
            let known = writes.next().is_none_or(|write| {
                write.stored == Stored::True && self.is_flag_of(gate, write.key)
            });
            known && writes.next().is_none()
        })
    }

    fn is_flag_of(&self, gate: &RecognizedGate<'_>, key: &str) -> bool {
        key == gate.flag_key || self.is_never_read(key)
    }

    fn is_never_read(&self, key: &str) -> bool {
        self.facts.reads.iter().all(|(read, _)| *read != key)
    }

    fn every_write_has_a_place(&self) -> bool {
        self.facts.writes.iter().all(|write| {
            let in_gate = std::iter::once(&self.init)
                .chain(&self.once)
                .any(|gate| span_contains(gate.region, write.span));
            in_gate || write.span == self.reset.memo_write || write.span == self.reset.state_write
        })
    }

    fn written_as_one_kind(&self, key: &str) -> bool {
        let mut writes = self.facts.writes.iter().filter(|write| write.key == key);
        if self.is_memo(key) {
            return writes.all(|write| {
                write.stored == Stored::EmptyObject || write.span == self.reset.memo_write
            });
        }
        let allowed = if key == self.reset.stored && self.shares_the_init_flag() {
            2
        } else {
            1
        };
        writes.count() <= allowed
    }

    fn every_key_has_one_kind(&self) -> bool {
        self.facts
            .writes
            .iter()
            .all(|write| self.written_as_one_kind(write.key))
    }

    fn flags_are_known(&self) -> bool {
        let of_a_gate = |gate: &RecognizedGate<'_>| {
            let mut writes = self
                .facts
                .writes
                .iter()
                .filter(|write| write.key == gate.flag_key);
            writes
                .all(|write| span_contains(gate.region, write.span) && write.stored == Stored::True)
        };
        let init = if self.shares_the_init_flag() {
            self.init.nullish
                && self.reset.stored == self.init.flag_key
                && self.init_sets_its_own_flag()
        } else {
            of_a_gate(self.init)
        };
        init && self.once.iter().all(|gate| of_a_gate(gate))
    }

    fn init_sets_its_own_flag(&self) -> bool {
        self.facts
            .writes_in(self.init.region)
            .any(|write| write.key == self.init.flag_key && write.stored == Stored::True)
    }

    fn state_is_known(&self) -> bool {
        self.reset.tested == self.reset.stored
            || (self.is_never_set(self.reset.tested) && self.is_never_read(self.reset.stored))
    }

    fn read_is_known(&self, key: &str, at: Span) -> bool {
        let gates = std::iter::once(&self.init).chain(&self.once);
        let tests_a_flag = gates
            .into_iter()
            .any(|gate| gate.flag_key == key && span_contains(gate.test, at));
        if tests_a_flag || (key == self.reset.tested && span_contains(self.reset.test, at)) {
            return true;
        }
        at.start >= self.init.region.end
            && self
                .facts
                .writes_in(self.init.region)
                .any(|write| write.key == key && write.stored == Stored::Function)
    }

    fn every_read_is_known(&self) -> bool {
        self.facts
            .reads
            .iter()
            .all(|(key, at)| self.read_is_known(key, *at))
    }

    fn entries_are_known(&self) -> bool {
        self.facts.entries.iter().all(|entry| {
            self.is_memo(entry.memo)
                && entry.key_text == self.facts.entries[0].key_text
                && entry.at >= self.init.region.end
                && entry.at >= self.reset.region.end
        })
    }

    fn proven(&self, straight: &[Span]) -> bool {
        self.init_is_known(straight)
            && self.once_is_known()
            && self.every_write_has_a_place()
            && self.every_key_has_one_kind()
            && self.flags_are_known()
            && self.state_is_known()
            && self.every_read_is_known()
            && self.entries_are_known()
    }

    fn is_watched(&self, memo: &str) -> bool {
        let used = |written: bool| {
            self.facts
                .entries
                .iter()
                .any(|entry| entry.memo == memo && entry.is_write == written)
        };
        used(true) && used(false)
    }

    fn every_call(&self) -> Vec<Span> {
        let mut spans = Vec::new();
        if self.is_never_set(self.init.flag_key) {
            spans.push(self.init.region);
        }
        if self.is_never_set(self.reset.tested) {
            spans.push(self.reset.region);
        }
        spans
    }

    fn gate_of(&self, write: Span) -> Span {
        std::iter::once(&self.init)
            .chain(&self.once)
            .map(|gate| gate.region)
            .find(|region| span_contains(*region, write))
            .unwrap_or(self.reset.region)
    }

    fn gate_shapes(&self) -> Vec<GateShape> {
        self.facts
            .writes
            .iter()
            .map(|write| GateShape {
                container: write.container,
                key: named(write.key),
                guard: self.gate_of(write.span),
            })
            .collect()
    }

    fn reset_shapes(&self) -> Vec<ResetShape> {
        let init = self.init_memo().map(|memo| ResetShape {
            guard: self.init.region,
            memo: named(memo),
        });
        let reset = ResetShape {
            guard: self.reset.region,
            memo: named(self.reset.memo),
        };
        init.into_iter().chain([reset]).collect()
    }

    fn memo_shapes(&self, owner: usize) -> Vec<MemoShape> {
        self.facts
            .entries
            .iter()
            .filter(|entry| entry.is_write && self.is_watched(entry.memo))
            .map(|entry| MemoShape {
                container: entry.container,
                key: entry.key,
                owner,
                container_key: Some(named(entry.memo)),
            })
            .collect()
    }

    fn unwatched(&self) -> Vec<PropKey> {
        self.init_memo()
            .into_iter()
            .chain([self.reset.memo])
            .filter(|memo| !self.is_watched(memo))
            .map(named)
            .collect()
    }

    fn conditional(&self) -> Vec<(Span, PropKey)> {
        self.once
            .iter()
            .map(|gate| {
                let written = self.facts.writes_in(gate.region).next();
                let key = written.map_or(gate.flag_key, |write| write.key);
                (gate.region, named(key))
            })
            .collect()
    }

    fn into_mixed(self, owner: usize) -> Mixed {
        Mixed {
            shape: MixedShape {
                owner,
                unwatched: self.unwatched(),
                every_call: self.every_call(),
                state: named(self.reset.stored),
            },
            gates: self.gate_shapes(),
            resets: self.reset_shapes(),
            memos: self.memo_shapes(owner),
            conditional: self.conditional(),
        }
    }
}

fn roles<'c, 'a>(
    program: &DecoderProgram<'a>,
    index: usize,
    collected: &'c Collected<'a>,
) -> Option<Roles<'c, 'a>> {
    let decoder = &program.decoders[index];
    let facts = Facts::of(program, decoder.name, collected)?;
    let (once, always): (Vec<_>, Vec<_>) =
        collected.gates.iter().partition(|gate| gate.conditional);
    let [init] = always.as_slice() else {
        return None;
    };
    let target = Decoder {
        function: decoder.function,
        name: decoder.name,
        index,
        string_array: program.string_array.name,
    };
    let reset = find_named(&target, init.flag_key)?;
    Some(Roles {
        facts,
        init,
        once,
        reset,
    })
}

fn prove(program: &DecoderProgram<'_>, index: usize, collected: &Collected<'_>) -> Option<Mixed> {
    let function = program.decoders[index].function;
    if opaque::reads_its_call(function) {
        return None;
    }
    let roles = roles(program, index, collected)?;
    let straight = straight::assignments_in(function, roles.init.region)?;
    roles.proven(&straight).then(|| roles.into_mixed(index))
}

fn untouched_by_others(owned: &[(Owner, Collected<'_>)], owner: Owner, name: &str) -> bool {
    owned
        .iter()
        .filter(|(other, _)| *other != owner)
        .flat_map(|(_, collected)| collected.accesses.iter())
        .all(|access| access.local || access.peel.root != name)
}

pub(super) fn find(
    program: &DecoderProgram<'_>,
    owned: &[(Owner, Collected<'_>)],
    allowed: &FxHashSet<usize>,
) -> Vec<Mixed> {
    owned
        .iter()
        .filter_map(|(owner, collected)| match owner {
            Owner::Decoder(index) if allowed.contains(index) => Some((*index, collected)),
            _ => None,
        })
        .filter(|(index, _)| {
            untouched_by_others(owned, Owner::Decoder(*index), program.decoders[*index].name)
        })
        .filter_map(|(index, collected)| prove(program, index, collected))
        .collect()
}
