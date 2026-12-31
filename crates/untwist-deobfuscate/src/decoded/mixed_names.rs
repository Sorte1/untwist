use untwist_eval::decode::{is_thrown_call, is_unproven_state, DecoderProgram, InterpEvaluator};
use untwist_eval::rotation::RotationMemo;

use super::budget::InputHeap;
use super::UnitResult;
use crate::bridge::DecodeRequest;
use crate::watched_units::{is_forbidden, note_decoded, Watched};

pub(super) fn is_worth_trying(request: &DecodeRequest<'_>, result: &UnitResult) -> bool {
    !request.only_called.is_empty()
        && result.as_ref().is_err_and(is_unproven_state)
        && !is_forbidden(Watched::CodeText)
}

pub(super) fn decoded<'a>(
    request: &DecodeRequest<'a>,
    program: &DecoderProgram<'a>,
    (memo, heap): (&mut RotationMemo, &mut InputHeap),
    unit_fuel: u64,
) -> Option<(InterpEvaluator, UnitResult)> {
    let mut evaluator = heap.evaluator(unit_fuel);
    evaluator.mixed_state = request.only_called.clone();
    let result = evaluator.decode_partial_with_memo(
        program,
        &request.calls,
        memo,
        &request.guard.escaped_decoders,
    );
    untwist_eval::stats::record(&evaluator.budget);
    heap.spend_fuel(evaluator.budget.steps_used());
    let improved = match &result {
        Ok(_) => true,
        Err(bail) => is_thrown_call(bail),
    };
    if improved {
        note_decoded(Watched::CodeText, &request.guard.names);
    }
    improved.then_some((evaluator, result))
}
