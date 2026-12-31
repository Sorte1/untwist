mod gates;
mod uses;

use oxc_span::Span;
use rustc_hash::FxHashSet;

use crate::decode::DecoderProgram;
use crate::value::{JsString, PropKey};

use super::collect::{Collected, TriggerKind};
use super::reset::{find_named, NamedReset};
use super::{span_text, GateShape, MemoShape, Owner, ResetShape};
use gates::{Gate, Held, Own, Write};
use uses::{Entry, Uses};

#[derive(Clone)]
pub struct MixedShape {
    pub owner: usize,
    pub unwatched: Vec<PropKey>,
    pub state: PropKey,
    pub flagged_memo: Option<PropKey>,
}

pub(super) struct Mixed {
    pub(super) shape: MixedShape,
    pub(super) gates: Vec<GateShape>,
    pub(super) resets: Vec<ResetShape>,
    pub(super) memos: Vec<MemoShape>,
    pub(super) conditional: Vec<(Span, PropKey)>,
}

fn named(key: &str) -> PropKey {
    PropKey::Name(JsString::from_str(key))
}

fn memos_of<'a>(init: &Gate<'a>, reset: &NamedReset<'a>) -> Vec<&'a str> {
    let created = init.writes.iter().filter(|write| write.held == Held::Fresh);
    created.map(|write| write.key).chain([reset.memo]).collect()
}

struct Roles<'a> {
    init: Gate<'a>,
    reset: NamedReset<'a>,
    once: Vec<Gate<'a>>,
    entries: Vec<Entry<'a>>,
}

impl<'a> Roles<'a> {
    fn writes(&self) -> impl Iterator<Item = (Span, &Write<'a>)> {
        std::iter::once(&self.init)
            .chain(&self.once)
            .flat_map(|gate| gate.writes.iter().map(|write| (gate.region, write)))
    }

    fn sets_its_own_flag(gate: &Gate<'_>) -> bool {
        gate.writes
            .iter()
            .any(|write| write.held == Held::True && write.key == gate.flag)
    }

    fn shares_one_flag(&self) -> bool {
        self.init.flag == self.reset.tested || self.init.flag == self.reset.stored
    }

    fn flag_is_a_memo(&self) -> bool {
        self.init.flag == self.reset.memo
    }

    fn repeats_the_init_gate(&self, gate: &Gate<'_>) -> bool {
        gate.flag == self.init.flag
            && Self::sets_its_own_flag(gate)
            && Self::sets_its_own_flag(&self.init)
            && !self.flag_is_a_memo()
            && !self.shares_one_flag()
    }

    fn has_mixed_names(&self) -> bool {
        let gates_agree =
            Self::sets_its_own_flag(&self.init) && self.once.iter().all(Self::sets_its_own_flag);
        let reset_agrees = self.reset.tested == self.reset.stored;
        let memos_agree = memos_of(&self.init, &self.reset)
            .into_iter()
            .chain(self.entries.iter().map(|entry| entry.memo))
            .all(|memo| memo == self.reset.memo);
        !(gates_agree && reset_agrees && memos_agree)
            || self.shares_one_flag()
            || self.flag_is_a_memo()
            || self
                .once
                .iter()
                .any(|gate| self.repeats_the_init_gate(gate))
    }

    fn once_names_are_apart(&self) -> bool {
        let shared: Vec<&str> = memos_of(&self.init, &self.reset)
            .into_iter()
            .chain([self.init.flag, self.reset.tested, self.reset.stored])
            .collect();
        self.once
            .iter()
            .filter(|gate| !self.repeats_the_init_gate(gate))
            .flat_map(|gate| gate.writes.iter().map(|write| write.key).chain([gate.flag]))
            .all(|name| !shared.contains(&name))
    }

    fn entries_share_a_key(&self, source_text: &str) -> bool {
        let text = |entry: &Entry<'_>| span_text(entry.key, source_text);
        self.entries
            .windows(2)
            .all(|pair| text(&pair[0]) == text(&pair[1]))
    }

    fn proven(&self, source_text: &str) -> bool {
        self.has_mixed_names()
            && self.once_names_are_apart()
            && (self.init.nullish || !self.shares_one_flag())
            && self.entries_share_a_key(source_text)
    }

    fn is_watched(&self, memo: &str) -> bool {
        let used = |is_write: bool| {
            let mut entries = self.entries.iter();
            entries.any(|entry| entry.memo == memo && entry.is_write == is_write)
        };
        used(true) && used(false)
    }

    fn gate_shapes(&self) -> Vec<GateShape> {
        let in_gates = self.writes().map(|(guard, write)| GateShape {
            container: write.container,
            key: named(write.key),
            guard,
        });
        let in_reset = self
            .reset
            .writes
            .iter()
            .zip([self.reset.memo, self.reset.stored])
            .map(|(container, key)| GateShape {
                container: *container,
                key: named(key),
                guard: self.reset.region,
            });
        in_gates.chain(in_reset).collect()
    }

    fn reset_shapes(&self) -> Vec<ResetShape> {
        let created = self.init.writes.iter();
        let init = created
            .filter(|write| write.held == Held::Fresh)
            .map(|write| ResetShape {
                guard: self.init.region,
                memo: named(write.key),
            });
        let reset = ResetShape {
            guard: self.reset.region,
            memo: named(self.reset.memo),
        };
        init.chain([reset]).collect()
    }

    fn memo_shapes(&self, owner: usize) -> Vec<MemoShape> {
        self.entries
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

    fn conditional(&self) -> Vec<(Span, PropKey)> {
        self.once
            .iter()
            .flat_map(|gate| {
                gate.writes
                    .iter()
                    .map(|write| (gate.region, named(write.key)))
            })
            .collect()
    }

    fn into_mixed(self, owner: usize) -> Mixed {
        let unwatched = memos_of(&self.init, &self.reset)
            .into_iter()
            .filter(|memo| !self.is_watched(memo))
            .map(named)
            .collect();
        Mixed {
            shape: MixedShape {
                owner,
                unwatched,
                state: named(self.reset.stored),
                flagged_memo: self.flag_is_a_memo().then(|| named(self.reset.memo)),
            },
            gates: self.gate_shapes(),
            resets: self.reset_shapes(),
            memos: self.memo_shapes(owner),
            conditional: self.conditional(),
        }
    }
}

fn helpers_of<'a>(collected: &Collected<'a>, name: &str) -> Vec<&'a str> {
    let writes = || {
        let writes = collected.function_writes.iter();
        writes.filter(|write| write.root == name)
    };
    writes()
        .map(|write| write.key)
        .filter(|key| {
            writes()
                .filter(|write| write.key == *key)
                .all(|write| write.function)
        })
        .collect()
}

fn keeps_no_other_state(collected: &Collected<'_>) -> bool {
    collected.triggers.iter().all(|trigger| {
        matches!(
            trigger.kind,
            TriggerKind::Member(_) | TriggerKind::Monitored
        )
    })
}

fn prove(program: &DecoderProgram<'_>, index: usize, collected: &Collected<'_>) -> Option<Mixed> {
    let decoder = &program.decoders[index];
    let statements = &decoder.function.body.as_ref()?.statements;
    let functions = helpers_of(collected, decoder.name);
    let own = Own {
        name: decoder.name,
        functions: &functions,
        gates: &collected.gates,
    };
    let init = own.init_gate(statements)?;
    let reset = find_named(statements, decoder.name, program.string_array.name)?;
    let memos = memos_of(&init, &reset);
    let uses = Uses::of(decoder.function, own, (&init, reset.region), memos)?;
    let roles = Roles {
        init,
        reset,
        once: uses.once,
        entries: uses.entries,
    };
    (keeps_no_other_state(collected) && roles.proven(program.source_text))
        .then(|| roles.into_mixed(index))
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
