use std::cell::RefCell;

use oxc_ast::ast::{Function, Program};
use oxc_semantic::Scoping;
use oxc_span::Span;
use rustc_hash::FxHashMap;
use untwist_eval::bail::{Bail, EvalResult};

use super::budget::{judging_fuel, spend_judging, UnitFuel};
use super::{aliased_writes, plain_text, InputHeap};
use crate::bridge::{DecodePlan, DecodeRequest};
use crate::mutants::uncalled_rotations_trusted;
use crate::notes;
use crate::proof::{alias_refusal, builtins_assumed_pristine, UsedNames};

type UnitKey = (usize, Span);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Proof {
    Decoded,
    Judged,
}

thread_local! {
    static QUIET: RefCell<FxHashMap<UnitKey, Proof>> = RefCell::new(FxHashMap::default());
}

pub(crate) fn forget_quiet_rotations() {
    QUIET.with(|quiet| drop(std::mem::take(&mut *quiet.borrow_mut())));
}

pub(crate) fn quiet_rotations_digest() -> u64 {
    use std::hash::BuildHasher;
    QUIET.with(|quiet| {
        let quiet = quiet.borrow();
        let folded = quiet.iter().fold(0u64, |folded, key| {
            folded ^ rustc_hash::FxBuildHasher.hash_one(key)
        });
        rustc_hash::FxBuildHasher.hash_one((quiet.len(), folded))
    })
}

pub(crate) fn rotates_quietly(unit: usize, array: &Function<'_>) -> bool {
    uncalled_rotations_trusted()
        || QUIET.with(|quiet| quiet.borrow().contains_key(&(unit, array.span)))
}

fn key_of(request: &DecodeRequest<'_>) -> UnitKey {
    (request.unit, request.program.string_array.function.span)
}

pub(super) fn record_decoded(request: &DecodeRequest<'_>) {
    QUIET.with(|quiet| quiet.borrow_mut().insert(key_of(request), Proof::Decoded));
}

fn is_decoded(request: &DecodeRequest<'_>) -> bool {
    QUIET.with(|quiet| quiet.borrow().get(&key_of(request)) == Some(&Proof::Decoded))
}

fn settle(request: &DecodeRequest<'_>, is_quiet: bool) {
    QUIET.with(|quiet| {
        let mut quiet = quiet.borrow_mut();
        match is_quiet {
            true => quiet.insert(key_of(request), Proof::Judged),
            false => quiet.remove(&key_of(request)),
        };
    });
}

fn rotate(
    request: &DecodeRequest<'_>,
    (fuel, judging): (UnitFuel, u64),
    heap: &mut InputHeap,
) -> EvalResult<()> {
    let unit_fuel = heap
        .unit_fuel(fuel.for_unit(request))
        .filter(|_| !heap.is_spent())
        .ok_or(Bail::Budget)?
        .min(judging);
    let mut evaluator = heap.evaluator(unit_fuel);
    let ran = evaluator.run_only_the_rotator(&request.program);
    untwist_eval::stats::record(&evaluator.budget);
    heap.spend_fuel(evaluator.budget.steps_used());
    spend_judging(evaluator.budget.steps_used(), &ran);
    let values = ran.clone().map(|()| Vec::new());
    heap.settle(&values, &evaluator.thrown_calls);
    ran
}

fn replaced_through_an_alias(
    (program, scoping): (&Program<'_>, &Scoping),
    used: &UsedNames<'_>,
) -> Option<(String, Span)> {
    [false, true].into_iter().find_map(|points_to| {
        let sites = aliased_writes((program, scoping), &FxHashMap::default(), points_to);
        alias_refusal(&sites, used, program.source_text)
            .map(|refusal| (refusal.message(), refusal.span))
    })
}

fn rotation_refusal(
    request: &DecodeRequest<'_>,
    view: (&Program<'_>, &Scoping),
    fuel: UnitFuel,
    heap: &mut InputHeap,
) -> Option<(String, Option<Span>)> {
    let rotation = match request.uncalled.as_ref()? {
        Ok(rotation) => rotation,
        Err(refusal) => return Some((refusal.message(), Some(refusal.span))),
    };
    let replaced = rotation
        .used_after_code
        .as_ref()
        .and_then(|used| replaced_through_an_alias(view, used));
    if let Some((message, span)) = replaced {
        return Some((message, Some(span)));
    }
    let spent = || Some((notes::ROTATION_STEPS_SPENT.to_string(), None));
    let Some(judging) = judging_fuel() else {
        return spent();
    };
    match rotate(request, (fuel, judging), heap) {
        Ok(()) => None,
        Err(Bail::LoopCap)
            if builtins_assumed_pristine()
                && plain_text::is_plain(&request.program.functions(), view.1) =>
        {
            None
        }
        Err(Bail::Fuel) if judging_fuel().is_none() => spent(),
        Err(Bail::Budget) => Some((notes::DECODE_BUDGET_SPENT.to_string(), None)),
        Err(bail) => Some((notes::decode_bailed(bail), None)),
    }
}

fn judged(
    request: &DecodeRequest<'_>,
    view: (&Program<'_>, &Scoping),
    fuel: UnitFuel,
    heap: &mut InputHeap,
) -> Option<(String, Option<Span>)> {
    let refusal = rotation_refusal(request, view, fuel, heap);
    settle(request, refusal.is_none() && request.uncalled.is_some());
    refusal
}

pub(super) fn judge_uncalled(
    plan: &DecodePlan<'_>,
    view: (&Program<'_>, &Scoping),
    fuel: UnitFuel,
    heap: &mut InputHeap,
) -> Vec<(String, Option<Span>)> {
    plan.requests
        .iter()
        .filter(|request| request.calls.is_empty() && !is_decoded(request))
        .filter_map(|request| judged(request, view, fuel, heap))
        .collect()
}
