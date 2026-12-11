use std::rc::Rc;

use super::super::InterpEvaluator;
use crate::budget::Budget;
use crate::heap::{spent_run_budget, HeapLedger};
use crate::rotation::MemoCounters;

use super::{Replayed, UnitResult};

pub(super) type HeapState = Option<(bool, u64, u64)>;

pub(super) fn heap_state(ledger: Option<&Rc<HeapLedger>>) -> HeapState {
    ledger.map(|ledger| (ledger.is_over(), ledger.limit(), ledger.live()))
}

pub(super) struct Marks {
    pub(super) notes: usize,
    pub(super) proto_reads: usize,
    pub(super) builtin_roots: usize,
}

pub(crate) struct Start {
    pub(super) steps_used: u64,
    pub(super) steps_left: u64,
    pub(super) heap: HeapState,
    pub(super) marks: Marks,
    budget: Budget,
    peak: Option<u64>,
    memo: MemoCounters,
}

impl Start {
    pub(crate) fn of(evaluator: &InterpEvaluator, memo: MemoCounters) -> Self {
        let ledger = evaluator.heap.as_ref();
        Self {
            steps_used: evaluator.budget.steps_used(),
            steps_left: evaluator.budget.steps_left(),
            heap: heap_state(ledger),
            marks: Marks {
                notes: evaluator.notes.len(),
                proto_reads: evaluator.proto_reads.len(),
                builtin_roots: evaluator.builtin_roots.len(),
            },
            budget: evaluator.budget,
            peak: ledger.map(|ledger| ledger.peak()),
            memo,
        }
    }

    pub(super) fn live(&self) -> u64 {
        self.heap.map_or(0, |(_, _, live)| live)
    }

    pub(super) fn spent_by(&self, evaluator: &InterpEvaluator) -> u64 {
        evaluator
            .budget
            .steps_used()
            .saturating_sub(self.steps_used)
    }
}

#[derive(Clone, Copy)]
enum Peak {
    Untracked,
    Raised(u64),
    Within(u64),
}

impl Peak {
    fn of(start: Option<u64>, end: Option<u64>) -> Option<Self> {
        match (start, end) {
            (None, None) => Some(Self::Untracked),
            (Some(start), Some(end)) if end > start => Some(Self::Raised(end)),
            (Some(start), Some(_)) => Some(Self::Within(start)),
            _ => None,
        }
    }

    fn holds_at(self, now: Option<u64>) -> bool {
        match (self, now) {
            (Self::Untracked, None) | (Self::Raised(_), Some(_)) => true,
            (Self::Within(bound), Some(now)) => now >= bound,
            _ => false,
        }
    }
}

pub(super) struct Spend {
    from: Budget,
    to: Budget,
    stored: usize,
    searches: usize,
    hits: usize,
    peak: Peak,
    held: bool,
}

fn shifted(searches: usize, hits: usize, stores: usize) -> Option<(usize, usize)> {
    if crate::mutants::held_counts_unshifted() {
        return Some((searches, hits));
    }
    Some((searches.checked_sub(stores)?, hits.saturating_add(stores)))
}

impl Spend {
    pub(super) fn of(
        start: &Start,
        evaluator: &InterpEvaluator,
        now: MemoCounters,
    ) -> Option<Self> {
        if now.stored != start.memo.stored {
            return None;
        }
        let end = evaluator.heap.as_ref().map(|ledger| ledger.peak());
        Some(Self {
            from: start.budget,
            to: evaluator.budget,
            stored: now.stored,
            searches: now.searches.saturating_sub(start.memo.searches),
            hits: now.hits.saturating_sub(start.memo.hits),
            peak: Peak::of(start.peak, end)?,
            held: false,
        })
    }

    pub(super) fn held(
        start: &Start,
        evaluator: &InterpEvaluator,
        now: MemoCounters,
    ) -> Option<Self> {
        let stores = now
            .stored
            .checked_sub(start.memo.stored)
            .filter(|stores| *stores > 0)?;
        let (searches, hits) = shifted(
            now.searches.saturating_sub(start.memo.searches),
            now.hits.saturating_sub(start.memo.hits),
            stores,
        )?;
        let end = evaluator.heap.as_ref().map(|ledger| ledger.peak());
        Peak::of(start.peak, end)?;
        Some(Self {
            from: start.budget,
            to: evaluator.budget,
            stored: now.stored,
            searches,
            hits,
            peak: end.map_or(Peak::Untracked, Peak::Within),
            held: true,
        })
    }

    pub(super) fn is_held(&self) -> bool {
        self.held
    }

    pub(super) fn into_held(self) -> Self {
        Self { held: true, ..self }
    }

    pub(super) fn replays_from(&self, start: &Start, now: MemoCounters) -> bool {
        self.from == start.budget
            && self.stored == now.stored
            && self.peak.holds_at(start.peak)
            && spent_run_budget().is_ok()
    }

    pub(super) fn replayed(&self, result: UnitResult) -> Replayed {
        Replayed {
            result,
            searches: self.searches,
            hits: self.hits,
            held: self.held,
        }
    }

    pub(super) fn replay(&self, evaluator: &mut InterpEvaluator) {
        evaluator.budget = self.to;
        if let (Some(ledger), Peak::Raised(peak)) = (evaluator.heap.as_ref(), self.peak) {
            ledger.raise_peak(peak);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Peak;

    #[test]
    fn a_run_that_raised_the_peak_replays_onto_any_ledger() {
        let peak = Peak::of(Some(10), Some(40)).expect("tracked");
        assert!(peak.holds_at(Some(0)));
        assert!(peak.holds_at(Some(100)));
        assert!(!peak.holds_at(None));
    }

    #[test]
    fn a_run_within_the_peak_replays_only_onto_a_ledger_as_high() {
        let peak = Peak::of(Some(40), Some(40)).expect("tracked");
        assert!(peak.holds_at(Some(40)));
        assert!(peak.holds_at(Some(41)));
        assert!(!peak.holds_at(Some(39)));
    }

    #[test]
    fn a_ledger_that_appeared_or_vanished_is_not_replayed() {
        assert!(Peak::of(None, Some(1)).is_none());
        assert!(Peak::of(Some(1), None).is_none());
        let untracked = Peak::of(None, None).expect("untracked");
        assert!(untracked.holds_at(None));
        assert!(!untracked.holds_at(Some(0)));
    }
}
