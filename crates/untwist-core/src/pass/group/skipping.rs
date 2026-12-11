use std::hash::{Hash, Hasher};

use oxc_semantic::Scoping;
use rustc_hash::FxHasher;

use super::super::skip::{Carried, Facts, Watch};
use super::super::{settled, skip, Note, PassOptions};
use super::PassGroup;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PassStamp {
    generation: u64,
    facts: u64,
    carried: Carried,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Before {
    code_text: bool,
    room: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Flags {
    deferred: bool,
    round: bool,
    answerable: Option<&'static str>,
    walk_whole: bool,
    binding_moved: bool,
}

impl Flags {
    fn of(opts: &PassOptions) -> Self {
        Self {
            deferred: opts.deferred_pending.get(),
            round: opts.round_requested.get(),
            answerable: opts.round_answerable.get(),
            walk_whole: opts.walk_whole.get(),
            binding_moved: opts.binding_moved.get(),
        }
    }

    fn apply(self, opts: &PassOptions) {
        opts.deferred_pending.set(self.deferred);
        opts.round_requested.set(self.round);
        opts.round_answerable.set(self.answerable);
        opts.walk_whole.set(self.walk_whole);
        opts.binding_moved.set(self.binding_moved);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Effects {
    notes: Vec<Note>,
    flags: Flags,
    code_text: (bool, bool),
    room: Option<(u64, u64)>,
    carried: Vec<Carried>,
}

fn generation(watch: Watch) -> u64 {
    match watch {
        Watch::Kinds { kinds, .. } => skip::generation_of(kinds),
        _ => settled::edits(),
    }
}

fn options_digest(opts: &PassOptions, hasher: &mut FxHasher) {
    (opts.unsafe_transforms, opts.extended, opts.max_iterations).hash(hasher);
    (
        opts.fuel,
        opts.heap_budget,
        opts.room.as_ref().map(|room| room.nesting()),
    )
        .hash(hasher);
    (
        opts.keep_function_names,
        opts.nested_root,
        opts.shares_init_order,
    )
        .hash(hasher);
    (opts.keep_script_globals, opts.keep_script_lexicals).hash(hasher);
    (opts.keep_captured_vars, opts.keep_var_positions).hash(hasher);
    (opts.scoping_patched.get(), opts.scoping_canonical.get()).hash(hasher);
    (opts.round_cap_undo.get(), &opts.disabled_rules).hash(hasher);
}

fn scoping_digest(scoping: &Scoping, hasher: &mut FxHasher) {
    let shape = (
        scoping.scopes_len(),
        scoping.symbols_len(),
        scoping.references_len(),
    );
    shape.hash(hasher);
}

fn replayed_room(recorded: Option<(u64, u64)>, now: Option<u64>) -> Option<Option<(u64, u64)>> {
    match (recorded, now) {
        (None, None) => Some(None),
        (Some((before, after)), Some(now)) if before == after => Some(Some((now, now))),
        (Some((before, after)), Some(now)) if before == now => Some(Some((before, after))),
        _ => None,
    }
}

fn replayed_code_text((before, after): (bool, bool), now: bool) -> Option<(bool, bool)> {
    match (before, after, now) {
        (before, after, now) if before == now => Some((now, after)),
        (false, false, true) => Some((true, true)),
        _ => None,
    }
}

impl<'a> PassGroup<'a> {
    fn base_digest(&self, scoping: &Scoping) -> FxHasher {
        let mut hasher = FxHasher::default();
        options_digest(&self.opts, &mut hasher);
        scoping_digest(scoping, &mut hasher);
        hasher
    }

    fn facts_digest(&self, base: &FxHasher, facts: Facts) -> u64 {
        let mut hasher = base.clone();
        facts.state().hash(&mut hasher);
        if facts.reads(Facts::DEFER) {
            self.opts.defer_disabled.get().hash(&mut hasher);
        }
        if facts.reads(Facts::CODE_TEXT) {
            self.opts.code_text.is_marked().hash(&mut hasher);
        }
        if facts.reads(Facts::ROOM) {
            self.opts
                .room
                .as_ref()
                .map(|room| room.print())
                .hash(&mut hasher);
        }
        hasher.finish()
    }

    pub(crate) fn stamps(&self, scoping: &Scoping) -> Option<Vec<PassStamp>> {
        if self.passes.is_empty() {
            return None;
        }
        let watches: Option<Vec<(Watch, Facts)>> = self
            .passes
            .iter()
            .map(|pass| {
                let watch = pass.watch();
                watch.facts().map(|facts| (watch, facts))
            })
            .collect();
        let watches = watches?;
        let base = self.base_digest(scoping);
        let stamps = self
            .passes
            .iter()
            .zip(watches)
            .map(|(pass, (watch, facts))| PassStamp {
                generation: generation(watch),
                facts: self.facts_digest(&base, facts),
                carried: pass.carried(),
            })
            .collect();
        Some(stamps)
    }

    pub(crate) fn may_skip(&self) -> bool {
        #[cfg(feature = "test-hooks")]
        if self.mode == super::Mode::Probe {
            return false;
        }
        self.parked.is_none() && !self.scope.steers_next()
    }

    pub(crate) fn replayable(
        &self,
        (recorded, effects): (&[PassStamp], &Effects),
        now: &[PassStamp],
    ) -> Option<Effects> {
        let sizes = [recorded.len(), now.len(), effects.carried.len()];
        if sizes.iter().any(|size| *size != self.passes.len()) {
            return None;
        }
        let mut carried = Vec::with_capacity(self.passes.len());
        for (pass, ((recorded, now), after)) in self
            .passes
            .iter()
            .zip(recorded.iter().zip(now).zip(&effects.carried))
        {
            if recorded.generation != now.generation || recorded.facts != now.facts {
                return None;
            }
            carried.push(pass.replayed((&recorded.carried, after), &now.carried)?);
        }
        let before = self.before();
        Some(Effects {
            notes: effects.notes.clone(),
            flags: effects.flags,
            code_text: replayed_code_text(effects.code_text, before.code_text)?,
            room: replayed_room(effects.room, before.room)?,
            carried,
        })
    }

    pub(crate) fn notes_len(&self) -> usize {
        self.notes.len()
    }

    pub(crate) fn before(&self) -> Before {
        Before {
            code_text: self.opts.code_text.is_marked(),
            room: self.opts.room.as_ref().map(|room| room.print()),
        }
    }

    pub(crate) fn effects(&self, notes_from: usize, before: Before) -> Effects {
        let after = self.before();
        Effects {
            notes: self.notes.get(notes_from..).unwrap_or_default().to_vec(),
            flags: Flags::of(&self.opts),
            code_text: (before.code_text, after.code_text),
            room: before.room.zip(after.room),
            carried: self.passes.iter().map(|pass| pass.carried()).collect(),
        }
    }

    fn replay(&mut self, effects: &Effects) {
        self.notes.extend(effects.notes.iter().cloned());
        effects.flags.apply(&self.opts);
        if effects.code_text.1 {
            self.opts.code_text.mark();
        }
        if let (Some(room), Some((before, after))) = (&self.opts.room, effects.room) {
            room.spend_print(before.saturating_sub(after));
        }
        for (pass, carried) in self.passes.iter_mut().zip(&effects.carried) {
            pass.carry(carried);
        }
    }

    pub(crate) fn skip_traversal(&mut self, effects: &Effects, scoping: &Scoping) {
        self.begin_scope(scoping.scopes_len());
        self.replay(effects);
        let settles = self.settles();
        self.scope.finish(&mut self.scratch.marks, settles, 0);
        #[cfg(feature = "test-hooks")]
        super::super::work::record(super::super::work::Traversal {
            skipped: true,
            first_pass: self.pass_names().first().copied().unwrap_or_default(),
            ..super::super::work::Traversal::default()
        });
    }
}
