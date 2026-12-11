mod audit;
mod key;
mod spend;
mod values;

use std::collections::VecDeque;
#[cfg(feature = "test-hooks")]
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use rustc_hash::FxHashSet;

use super::{Call, Decoded, DecoderProgram, InterpEvaluator};
use crate::bail::{Bail, EvalResult};
use crate::object::ProtoRead;
use crate::rotation::MemoCounters;

pub use audit::audit_held_units_for_tests;
#[cfg(feature = "test-hooks")]
pub use audit::held_replays_for_tests;
pub(crate) use audit::{auditing, note_replay, Fresh};
use key::{machinery_digest, unit_key};
pub(crate) use spend::Start;
use spend::{heap_state, Marks, Spend};
use values::KeptValues;

const KEPT_UNITS: usize = 64;

const KEEP_FROM_STEPS: u64 = 1 << 22;

const CALL_STEPS: u64 = 1 << 8;

const FIRST_KEEP_BYTES: u64 = 1 << 20;

pub(crate) type UnitKey = [u8; 16];

type MachineryDigest = [u8; 16];

type UnitResult = EvalResult<Vec<Option<Decoded>>>;

#[cfg(feature = "test-hooks")]
static KEEPING_OFF: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "test-hooks")]
static ARGUMENTS_UNKEYED: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "test-hooks")]
static KEEP_FROM: AtomicU64 = AtomicU64::new(KEEP_FROM_STEPS);

#[cfg(feature = "test-hooks")]
pub(crate) fn set_keep_from_steps(steps: Option<u64>) {
    KEEP_FROM.store(steps.unwrap_or(KEEP_FROM_STEPS), Ordering::SeqCst);
}

fn keep_from_steps() -> u64 {
    #[cfg(feature = "test-hooks")]
    return KEEP_FROM.load(Ordering::SeqCst);
    #[cfg(not(feature = "test-hooks"))]
    return KEEP_FROM_STEPS;
}

#[cfg(feature = "test-hooks")]
pub(crate) fn set_keeping(on: bool) {
    KEEPING_OFF.store(!on, Ordering::SeqCst);
}

#[cfg(feature = "test-hooks")]
pub(crate) fn set_arguments_unkeyed(on: bool) {
    ARGUMENTS_UNKEYED.store(on, Ordering::SeqCst);
}

fn keeping() -> bool {
    #[cfg(feature = "test-hooks")]
    return !KEEPING_OFF.load(Ordering::SeqCst) && !crate::test_hooks::recording_units();
    #[cfg(not(feature = "test-hooks"))]
    return true;
}

fn arguments_keyed() -> bool {
    #[cfg(feature = "test-hooks")]
    return !ARGUMENTS_UNKEYED.load(Ordering::SeqCst);
    #[cfg(not(feature = "test-hooks"))]
    return true;
}

fn work(spent_steps: u64, calls: usize) -> u64 {
    spent_steps.saturating_add((calls as u64).saturating_mul(CALL_STEPS))
}

struct Effects {
    notes: Vec<String>,
    proto_reads: Vec<ProtoRead>,
    builtin_roots: Vec<&'static str>,
}

impl Effects {
    fn of(evaluator: &InterpEvaluator, marks: &Marks) -> Self {
        Self {
            notes: tail(&evaluator.notes, marks.notes),
            proto_reads: tail(&evaluator.proto_reads, marks.proto_reads),
            builtin_roots: tail(&evaluator.builtin_roots, marks.builtin_roots),
        }
    }

    fn copied_to(&self, evaluator: &mut InterpEvaluator) {
        evaluator.notes.extend(self.notes.iter().cloned());
        evaluator
            .proto_reads
            .extend(self.proto_reads.iter().cloned());
        evaluator
            .builtin_roots
            .extend(self.builtin_roots.iter().copied());
    }

    fn moved_to(self, evaluator: &mut InterpEvaluator) {
        evaluator.notes.extend(self.notes);
        evaluator.proto_reads.extend(self.proto_reads);
        evaluator.builtin_roots.extend(self.builtin_roots);
    }
}

struct KeptUnit<T> {
    key: UnitKey,
    outcome: T,
    spend: Spend,
    effects: Effects,
}

type Shelf<T> = VecDeque<KeptUnit<T>>;

fn shelve<T>(shelf: &mut Shelf<T>, kept: KeptUnit<T>) {
    if shelf.len() >= KEPT_UNITS {
        shelf.pop_front();
    }
    shelf.push_back(kept);
}

enum Outcome {
    Values(KeptValues),
    Failed(Bail),
}

impl Outcome {
    fn held_bytes(&self) -> u64 {
        match self {
            Self::Values(values) => values.held_bytes(),
            Self::Failed(_) => 0,
        }
    }

    fn of(start: &Start, evaluator: &InterpEvaluator, result: &UnitResult) -> Option<Self> {
        if !evaluator.thrown_calls.is_empty() {
            return None;
        }
        let ledger = evaluator.heap.as_ref();
        match result {
            Ok(_) if ledger.is_some_and(|ledger| ledger.is_over()) => None,
            Ok(values) => {
                let values = KeptValues::of(values, ledger)?;
                let held = start.live().saturating_add(values.charged_bytes());
                (ledger.map(|ledger| ledger.live()) == ledger.map(|_| held))
                    .then_some(Self::Values(values))
            }
            Err(Bail::RunBudget(_)) => None,
            Err(bail) => (start.heap == heap_state(ledger)).then(|| Self::Failed(bail.clone())),
        }
    }
}

pub(crate) struct Replayed {
    pub(crate) result: UnitResult,
    pub(crate) searches: usize,
    pub(crate) hits: usize,
    pub(crate) held: bool,
}

#[derive(Default)]
pub(crate) struct KeptUnits {
    entries: Shelf<KeptValues>,
    failures: Shelf<Bail>,
    sighted: FxHashSet<Sighting>,
    replayed: FxHashSet<UnitKey>,
    held: Vec<KeptUnit<KeptValues>>,
    holding: bool,
    hits: usize,
    failure_hits: usize,
}

impl KeptUnits {
    pub(crate) fn hits(&self) -> usize {
        self.hits
    }

    pub(crate) fn failure_hits(&self) -> usize {
        self.failure_hits
    }

    pub(crate) fn replay(
        &mut self,
        key: &UnitKey,
        (start, now): (&Start, MemoCounters),
        evaluator: &mut InterpEvaluator,
    ) -> Option<Replayed> {
        let replays =
            |kept_key: &UnitKey, spend: &Spend| kept_key == key && spend.replays_from(start, now);
        if let Some(failed) = self
            .failures
            .iter()
            .find(|kept| replays(&kept.key, &kept.spend))
        {
            self.failure_hits += 1;
            failed.spend.replay(evaluator);
            failed.effects.copied_to(evaluator);
            return Some(failed.spend.replayed(Err(failed.outcome.clone())));
        }
        let position = self
            .entries
            .iter()
            .position(|kept| replays(&kept.key, &kept.spend))?;
        let kept = self.entries.remove(position)?;
        self.replayed.insert(kept.key);
        self.hits += 1;
        let result = Ok(kept.outcome.charged(evaluator.heap.as_ref()));
        kept.spend.replay(evaluator);
        kept.effects.moved_to(evaluator);
        Some(kept.spend.replayed(result))
    }

    pub(crate) fn early_key(
        &self,
        start: &Start,
        (program, calls, escaped_decoders): Unit<'_, '_>,
    ) -> Option<UnitKey> {
        if (self.entries.is_empty() && self.failures.is_empty()) || !keeping() {
            return None;
        }
        Some(unit_key(
            start,
            &machinery_digest(program),
            calls,
            escaped_decoders,
        ))
    }

    pub(crate) fn keep(
        &mut self,
        (early, start): (Option<UnitKey>, Start),
        (unit, now): (Unit<'_, '_>, MemoCounters),
        evaluator: &InterpEvaluator,
        result: &UnitResult,
    ) {
        let (program, calls, escaped_decoders) = unit;
        let spent = start.spent_by(evaluator);
        if work(spent, calls.len()) < keep_from_steps() || !keeping() {
            return;
        }
        let again = !self.sighted.insert(Sighting::of(program, calls));
        let values = result.is_ok();
        let holding = values && self.holding;
        let Some(spend) = Spend::of(&start, evaluator, now)
            .or_else(|| Spend::held(&start, evaluator, now).filter(|_| holding))
        else {
            return;
        };
        let first = values && !again;
        if first && spent < keep_from_steps() && !holding {
            return;
        }
        let Some(outcome) = Outcome::of(&start, evaluator, result) else {
            return;
        };
        let unproven =
            first && (spent < keep_from_steps() || outcome.held_bytes() > FIRST_KEEP_BYTES);
        if unproven && !holding {
            return;
        }
        let key = early.unwrap_or_else(|| {
            unit_key(&start, &machinery_digest(program), calls, escaped_decoders)
        });
        if values && self.replayed.contains(&key) {
            return;
        }
        let effects = Effects::of(evaluator, &start.marks);
        match outcome {
            Outcome::Values(outcome) if spend.is_held() || unproven => self.held.push(KeptUnit {
                key,
                outcome,
                spend: spend.into_held(),
                effects,
            }),
            outcome => self.shelve_outcome(key, outcome, spend, effects),
        }
    }

    fn shelve_outcome(&mut self, key: UnitKey, outcome: Outcome, spend: Spend, effects: Effects) {
        self.entries.retain(|kept| kept.key != key);
        self.failures.retain(|kept| kept.key != key);
        match outcome {
            Outcome::Values(outcome) => shelve(
                &mut self.entries,
                KeptUnit {
                    key,
                    outcome,
                    spend,
                    effects,
                },
            ),
            Outcome::Failed(outcome) => shelve(
                &mut self.failures,
                KeptUnit {
                    key,
                    outcome,
                    spend,
                    effects,
                },
            ),
        }
    }

    pub(crate) fn keep_held(&mut self) {
        for kept in std::mem::take(&mut self.held) {
            self.shelve_outcome(
                kept.key,
                Outcome::Values(kept.outcome),
                kept.spend,
                kept.effects,
            );
        }
    }

    pub(crate) fn hold(&mut self, holding: bool) {
        self.holding = holding;
    }

    pub(crate) fn drop_held(&mut self) {
        self.held.clear();
        self.holding = false;
    }

    pub(crate) fn replays_held(&self, key: &UnitKey, (start, now): (&Start, MemoCounters)) -> bool {
        let replays =
            |kept_key: &UnitKey, spend: &Spend| kept_key == key && spend.replays_from(start, now);
        let failed = self
            .failures
            .iter()
            .any(|kept| replays(&kept.key, &kept.spend));
        !failed
            && self
                .entries
                .iter()
                .find(|kept| replays(&kept.key, &kept.spend))
                .is_some_and(|kept| kept.spend.is_held())
    }
}

#[derive(PartialEq, Eq, Hash)]
struct Sighting {
    source_len: usize,
    array: (u32, u32),
    decoders: usize,
    calls: usize,
}

impl Sighting {
    fn of(program: &DecoderProgram<'_>, calls: &[Call<'_>]) -> Self {
        let array = program.string_array.function.span;
        Self {
            source_len: program.source_text.len(),
            array: (array.start, array.end),
            decoders: program.decoders.len(),
            calls: calls.len(),
        }
    }
}

pub(crate) type Unit<'u, 'a> = (&'u DecoderProgram<'a>, &'u [Call<'a>], &'u FxHashSet<usize>);

fn tail<T: Clone>(all: &[T], from: usize) -> Vec<T> {
    all.get(from..).unwrap_or_default().to_vec()
}
