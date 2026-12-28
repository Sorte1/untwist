use untwist_core::pass::Carried;
use untwist_eval::stats::DecodeStats;

use super::budget::{HeapMark, JUDGING_STEPS};
use crate::skip_state;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct RunMark {
    pub(super) started: HeapMark,
    pub(super) needed: u64,
    pub(super) spent: u64,
    pub(super) stats: DecodeStats,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Snapshot {
    pub(super) defer_budget: u32,
    pub(super) heap: HeapMark,
    pub(super) run: RunMark,
    pub(super) verdicts: u64,
}

const STATS_LEN: usize = 4;
const LEN: usize = 2 * HeapMark::LEN + STATS_LEN + 4;

fn stats_values(stats: DecodeStats) -> [u64; STATS_LEN] {
    [
        stats.steps,
        stats.peak_unit_steps,
        u64::from(stats.units),
        u64::from(stats.peak_call_depth),
    ]
}

fn parse_stats(values: &[u64]) -> Option<DecodeStats> {
    let [steps, peak_unit_steps, units, peak_call_depth] = *values else {
        return None;
    };
    Some(DecodeStats {
        steps,
        peak_unit_steps,
        units: u32::try_from(units).ok()?,
        peak_call_depth: u32::try_from(peak_call_depth).ok()?,
    })
}

impl Snapshot {
    fn values(&self) -> Vec<u64> {
        let mut values = Vec::with_capacity(LEN);
        values.push(u64::from(self.defer_budget));
        values.extend(self.heap.values());
        values.extend(self.run.started.values());
        values.extend([self.run.needed, self.run.spent]);
        values.extend(stats_values(self.run.stats));
        values.push(self.verdicts);
        values
    }

    fn parse(values: &[u64]) -> Option<Self> {
        if values.len() != LEN {
            return None;
        }
        let (&defer_budget, rest) = values.split_first()?;
        let (heap, rest) = rest.split_at_checked(HeapMark::LEN)?;
        let (started, rest) = rest.split_at_checked(HeapMark::LEN)?;
        let (&[needed, spent], rest) = rest.split_first_chunk::<2>()?;
        let (stats, rest) = rest.split_at_checked(STATS_LEN)?;
        Some(Self {
            defer_budget: u32::try_from(defer_budget).ok()?,
            heap: HeapMark::parse(heap)?,
            run: RunMark {
                started: HeapMark::parse(started)?,
                needed,
                spent,
                stats: parse_stats(stats)?,
            },
            verdicts: *rest.first()?,
        })
    }
}

pub(super) fn carried(snapshot: &Snapshot, fixed: &[u64]) -> Carried {
    skip_state::carried(&snapshot.values(), fixed)
}

pub(super) fn carry(carried: &Carried) -> Option<Snapshot> {
    Snapshot::parse(skip_state::carry(carried))
}

pub(super) fn replayed(recorded: (&Carried, &Carried), now: &Carried) -> Option<Carried> {
    skip_state::replayed_by(recorded, now, |[from, to, at]| {
        let from = Snapshot::parse(from)?;
        let to = Snapshot::parse(to)?;
        let at = Snapshot::parse(at)?;
        resumed(&from, &to, &at).map(|snapshot| snapshot.values())
    })
}

fn fuel_holds(recorded: Option<u64>, now: Option<u64>, needed: u64) -> bool {
    match (recorded, now) {
        (None, None) => true,
        (Some(recorded), Some(now)) => recorded == now || (recorded >= needed && now >= needed),
        _ => false,
    }
}

fn judged_by(to: &Snapshot) -> u64 {
    to.heap.judged.saturating_sub(to.run.started.judged)
}

fn judging_holds(to: &Snapshot, at: &Snapshot) -> bool {
    to.run.started.judged == at.heap.judged
        || (to.heap.judged < JUDGING_STEPS && at.heap.judged + judged_by(to) < JUDGING_STEPS)
}

fn heap_holds(to: &Snapshot, at: &Snapshot) -> bool {
    let started = to.run.started;
    let now = at.heap;
    started.ledger
        && now.ledger
        && (now.limit, now.live, now.inline) == (started.limit, started.live, started.inline)
        && to.heap.live == started.live
        && fuel_holds(started.fuel, now.fuel, to.run.needed)
        && judging_holds(to, at)
}

fn resumed(from: &Snapshot, to: &Snapshot, at: &Snapshot) -> Option<Snapshot> {
    let fresh = from.run == RunMark::default() && at.run == RunMark::default();
    let same = fresh && from.defer_budget == at.defer_budget && at.verdicts == to.verdicts;
    (same && heap_holds(to, at)).then(|| Snapshot {
        defer_budget: to.defer_budget,
        heap: HeapMark {
            fuel: at.heap.fuel.map(|left| left.saturating_sub(to.run.spent)),
            peak: at.heap.peak.max(to.heap.peak),
            judged: at.heap.judged.saturating_add(judged_by(to)),
            ..to.heap
        },
        run: RunMark {
            started: at.heap,
            ..to.run
        },
        verdicts: to.verdicts,
    })
}

#[cfg(test)]
mod tests {
    use super::{carried, carry, replayed, HeapMark, RunMark, Snapshot, JUDGING_STEPS};
    use untwist_eval::stats::DecodeStats;

    fn heap(fuel: u64, peak: u64) -> HeapMark {
        HeapMark {
            ledger: true,
            limit: 1 << 20,
            live: 0,
            peak,
            inline: 1 << 10,
            fuel: Some(fuel),
            judged: 0,
        }
    }

    fn fresh(fuel: u64, peak: u64) -> Snapshot {
        Snapshot {
            defer_budget: 5,
            heap: heap(fuel, peak),
            run: RunMark::default(),
            verdicts: 3,
        }
    }

    fn ran(started: HeapMark, needed: u64, spent: u64) -> Snapshot {
        Snapshot {
            defer_budget: 4,
            heap: HeapMark {
                fuel: started.fuel.map(|fuel| fuel - spent),
                peak: started.peak + 100,
                ..started
            },
            run: RunMark {
                started,
                needed,
                spent,
                stats: DecodeStats {
                    steps: spent,
                    peak_unit_steps: spent,
                    units: 1,
                    peak_call_depth: 2,
                },
            },
            verdicts: 3,
        }
    }

    fn replay(from: &Snapshot, to: &Snapshot, now: &Snapshot) -> Option<Snapshot> {
        let (from, to, now) = (carried(from, &[]), carried(to, &[]), carried(now, &[]));
        carry(&replayed((&from, &to), &now)?)
    }

    #[test]
    fn a_snapshot_survives_its_carried_form() {
        let snapshot = ran(heap(1000, 0), 400, 300);
        assert_eq!(carry(&carried(&snapshot, &[9])), Some(snapshot));
    }

    fn judged(from: u64, to: u64) -> Snapshot {
        let mut run = ran(heap(1000, 0), 400, 300);
        run.run.started.judged = from;
        run.heap.judged = to;
        run
    }

    fn fresh_judged(judged: u64) -> Snapshot {
        let mut now = fresh(1000, 0);
        now.heap.judged = judged;
        now
    }

    #[test]
    fn a_skip_judges_again_only_while_the_shared_judging_steps_last() {
        let from = fresh(1000, 0);
        let run = judged(0, 10);
        let again = replay(&from, &run, &fresh_judged(5)).expect("replayable");
        assert_eq!(again.heap.judged, 15);
        assert!(replay(&from, &run, &fresh_judged(JUDGING_STEPS - 10)).is_none());
        let clamped = judged(JUDGING_STEPS - 10, JUDGING_STEPS);
        assert!(replay(&from, &clamped, &fresh_judged(0)).is_none());
        assert!(replay(&from, &clamped, &fresh_judged(JUDGING_STEPS - 10)).is_some());
    }

    #[test]
    fn a_skip_after_an_unclamped_run_spends_the_same_fuel_again() {
        let from = fresh(1000, 0);
        let to = ran(heap(1000, 0), 400, 300);
        let now = fresh(700, 100);
        let replayed = replay(&from, &to, &now).expect("replayable");
        assert_eq!(replayed.heap.fuel, Some(400));
        assert_eq!(replayed.heap.peak, 100);
        assert_eq!(replayed.run.started, now.heap);
        assert_eq!(replayed.run.stats, to.run.stats);
        assert_eq!(replayed.defer_budget, 4);
    }

    #[test]
    fn a_skip_whose_units_would_get_less_fuel_is_refused() {
        let from = fresh(1000, 0);
        let to = ran(heap(1000, 0), 400, 300);
        assert_eq!(replay(&from, &to, &fresh(399, 100)), None);
        let clamped = ran(heap(350, 0), 400, 300);
        assert_eq!(replay(&fresh(350, 0), &clamped, &fresh(700, 100)), None);
        assert!(replay(&fresh(350, 0), &clamped, &fresh(350, 100)).is_some());
    }

    #[test]
    fn a_skip_needs_the_inline_room_and_live_heap_the_run_started_from() {
        let from = fresh(1000, 0);
        let to = ran(heap(1000, 0), 400, 300);
        let mut spent = fresh(700, 100);
        spent.heap.inline = 1 << 63;
        assert_eq!(replay(&from, &to, &spent), None);
        let mut held = fresh(700, 100);
        held.heap.live = 8;
        assert_eq!(replay(&from, &to, &held), None);
    }

    #[test]
    fn a_skip_needs_the_verdicts_the_run_left() {
        let from = fresh(1000, 0);
        let mut to = ran(heap(1000, 0), 400, 300);
        to.verdicts = 4;
        assert_eq!(replay(&from, &to, &fresh(700, 100)), None);
        let mut now = fresh(700, 100);
        now.verdicts = 4;
        assert!(replay(&from, &to, &now).is_some());
    }

    #[test]
    fn a_skip_needs_a_ledger_the_run_started_from() {
        let from = fresh(1000, 0);
        let mut unstarted = heap(1000, 0);
        unstarted.ledger = false;
        let to = ran(unstarted, 400, 300);
        assert_eq!(replay(&from, &to, &fresh(700, 100)), None);
    }
}
