use std::hash::{BuildHasher, Hash, Hasher};

use oxc_span::Span;
use rustc_hash::{FxBuildHasher, FxHashSet, FxHasher};
use untwist_core::pass::{Carried, Facts, Watch};

use crate::calls::{call_flags, restore_call_flags, CallFlags};
use crate::legacy_reach::deferral_digest;
use crate::proof::{points_to_gave_up, restore_points_to_gave_up};
use crate::stamp::RefusedByDecode;
use crate::string_array::legacy::lifted_any;
use crate::write_only::{restore_write_only_flags, write_only_flags};

pub(crate) const UNCHANGED_PROGRAM: Watch = Watch::Program(Facts::NONE);

fn world_flags() -> u64 {
    let [dynamic, retry] = call_flags().bits();
    let [sequenced, sweep] = write_only_flags();
    [dynamic, retry, sequenced, sweep, points_to_gave_up()]
        .iter()
        .enumerate()
        .fold(0, |bits, (at, on)| bits | (u64::from(*on) << at))
}

fn restore_world_flags(bits: u64) {
    let on = |at: u32| bits >> at & 1 == 1;
    restore_call_flags(CallFlags::of([on(0), on(1)]));
    restore_write_only_flags([on(2), on(3)]);
    restore_points_to_gave_up(on(4));
}

fn world_fixed() -> u64 {
    let mut hasher = FxHasher::default();
    (deferral_digest(), lifted_any()).hash(&mut hasher);
    hasher.finish()
}

pub(crate) fn world() -> u64 {
    FxBuildHasher.hash_one((world_flags(), world_fixed()))
}

pub(crate) fn spans_digest<'s>(spans: impl Iterator<Item = &'s Span>) -> u64 {
    let (count, folded) = spans.fold((0u64, 0u64), |(count, folded), span| {
        (count + 1, folded ^ FxBuildHasher.hash_one(span))
    });
    FxBuildHasher.hash_one((count, folded))
}

pub(crate) fn refused_digest(refused: &RefusedByDecode) -> u64 {
    refused.borrow().len() as u64
}

pub(crate) fn set_digest(set: Option<&FxHashSet<Span>>) -> u64 {
    set.map_or(u64::MAX, |set| spans_digest(set.iter()))
}

pub(crate) fn carried(own: &[u64], fixed: &[u64]) -> Carried {
    let mut values = Vec::with_capacity(own.len() + fixed.len() + 3);
    values.push(own.len() as u64);
    values.extend_from_slice(own);
    values.push(world_flags());
    values.push(world_fixed());
    values.extend_from_slice(fixed);
    Carried::new(values)
}

struct Split<'c> {
    own: &'c [u64],
    flags: u64,
    fixed: &'c [u64],
}

fn split(carried: &Carried) -> Option<Split<'_>> {
    let (&own, rest) = carried.values().split_first()?;
    let own = usize::try_from(own).ok()?;
    let (own, rest) = rest.split_at_checked(own)?;
    let (&flags, fixed) = rest.split_first()?;
    Some(Split { own, flags, fixed })
}

pub(crate) fn replayed((before, after): (&Carried, &Carried), now: &Carried) -> Option<Carried> {
    if before != now {
        return None;
    }
    let (from, to) = (split(before)?, split(after)?);
    (from.fixed == to.fixed).then(|| after.clone())
}

pub(crate) fn carry(carried: &Carried) -> &[u64] {
    let Some(split) = split(carried) else {
        return &[];
    };
    restore_world_flags(split.flags);
    split.own
}

#[cfg(test)]
mod tests {
    use super::{carried, carry, replayed, world_flags};
    use crate::calls::{call_flags, restore_call_flags, CallFlags};

    #[test]
    fn a_run_that_moved_fixed_state_is_never_replayed() {
        let before = carried(&[0], &[7]);
        let after = carried(&[1], &[8]);
        assert_eq!(replayed((&before, &after), &before), None);
    }

    #[test]
    fn a_run_that_moved_only_settable_state_replays_its_end_state() {
        let before = carried(&[0], &[7]);
        let after = carried(&[1], &[7]);
        assert_eq!(replayed((&before, &after), &before), Some(after));
    }

    #[test]
    fn a_skip_needs_the_state_the_recorded_run_started_from() {
        let before = carried(&[0], &[7]);
        let now = carried(&[1], &[7]);
        assert_eq!(replayed((&before, &before), &now), None);
    }

    #[test]
    fn carrying_restores_the_world_flags_and_returns_the_pass_state() {
        let saved = call_flags();
        restore_call_flags(CallFlags::of([true, false]));
        let recorded = carried(&[5, 6], &[]);
        restore_call_flags(CallFlags::of([false, true]));
        let flags = world_flags();
        assert_eq!(carry(&recorded), &[5, 6]);
        assert_eq!(call_flags().bits(), [true, false]);
        assert_ne!(world_flags(), flags);
        restore_call_flags(saved);
    }
}
