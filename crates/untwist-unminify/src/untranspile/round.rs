use oxc_ast::ast::Program;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use untwist_core::pass::{Interest, Note, NoteKind};

use super::builtins::Builtins;
use super::spread::Gate;
use super::trust::{self, Trust};
use super::{identify, UntranspileHelpers, ASKING_ROUNDS, PASS};
use crate::notes::UNTRANSPILE_HELPER_UNTRUSTED;

#[derive(Clone, Copy)]
pub struct TrustAsk {
    pub symbol: SymbolId,
    pub declared: bool,
    pub at: usize,
}

#[derive(Clone, Copy)]
pub struct Entry {
    pub asking_rounds: u8,
    pub gate: Gate<'static>,
    pub dormant: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    identified: bool,
    asked: bool,
    asking: bool,
    builtins: Builtins,
    partial: bool,
    promise_written: bool,
    hazard: Option<bool>,
    safe: bool,
    unsafe_: bool,
    dormant: bool,
    define_quiet: bool,
    armed: bool,
    parent_calls: bool,
    prototypes: bool,
    retired: Interest,
}

impl Default for View {
    fn default() -> Self {
        Self {
            identified: false,
            asked: false,
            asking: false,
            builtins: Builtins::Unknown,
            partial: false,
            promise_written: false,
            hazard: None,
            safe: false,
            unsafe_: false,
            dormant: false,
            define_quiet: false,
            armed: false,
            parent_calls: false,
            prototypes: false,
            retired: Interest::NONE,
        }
    }
}

pub fn gather(program: &Program<'_>, scoping: &Scoping, module: bool, unsafe_: bool) -> Trust {
    trust::gather(program, scoping, module, module || unsafe_)
}

pub fn trusted(
    trust: &Trust,
    (symbol, declared): (SymbolId, bool),
    module: bool,
    scoping: &Scoping,
) -> bool {
    (!declared || trust.settled(symbol)) && trust.global_kept(symbol, module, scoping)
}

fn untrusted(at: usize) -> (usize, Note) {
    let note = Note {
        pass: PASS,
        kind: NoteKind::Refusal,
        message: UNTRANSPILE_HELPER_UNTRUSTED.to_string(),
        span: None,
    };
    (at, note)
}

impl UntranspileHelpers {
    pub(super) fn view(&self, entry: Entry, (parent_calls, prototypes): (bool, bool)) -> View {
        View {
            identified: self.identified,
            asked: self.asked.get(),
            asking: entry.asking_rounds <= ASKING_ROUNDS,
            builtins: self.builtins,
            partial: self.partial,
            promise_written: self.promise_written,
            hazard: self.hazard,
            safe: entry.gate.safe,
            unsafe_: entry.gate.unsafe_,
            dormant: entry.dormant,
            define_quiet: self.define_quiet,
            armed: self.keys.armed(),
            parent_calls,
            prototypes,
            retired: self.retired_with(entry.dormant, entry.gate.safe),
        }
    }

    fn next_entry(&self, unsafe_transforms: bool) -> Option<Entry> {
        if self.hazard.is_none() || self.scans_builtins(unsafe_transforms) {
            return None;
        }
        let entry = self.entry(unsafe_transforms);
        if entry.gate.unsafe_ && (self.class_seen || self.open_waiting) {
            return None;
        }
        (self.view(entry, (false, false)) == self.entered).then_some(entry)
    }

    pub(super) fn answer(
        &mut self,
        program: &Program<'_>,
        scoping: &Scoping,
        unsafe_transforms: bool,
    ) -> Option<Vec<(usize, Note)>> {
        if self.trust_asks.is_empty() || !self.define_idle || identify::recording() {
            return None;
        }
        let entry = self.next_entry(unsafe_transforms)?;
        let module = self.module;
        let trust = self
            .prepared_trust
            .insert(gather(program, scoping, module, unsafe_transforms));
        let refused = self
            .trust_asks
            .iter()
            .all(|ask| !trusted(trust, (ask.symbol, ask.declared), module, scoping));
        if !refused {
            return None;
        }
        self.prepared_trust = None;
        self.asking_rounds = entry.asking_rounds;
        Some(
            self.trust_asks
                .iter()
                .map(|ask| untrusted(ask.at))
                .collect(),
        )
    }
}
