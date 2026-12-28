use oxc_ast::ast::Program;
use oxc_semantic::Scoping;
use untwist_core::ast_util::code_text::names_a_code_runner;
use untwist_eval::decode::{is_thrown_call, is_unproven_state, DecoderProgram, InterpEvaluator};
use untwist_eval::rotation::RotationMemo;

use super::budget::InputHeap;
use super::UnitResult;
use crate::bridge::DecodeRequest;

pub(super) fn is_worth_trying(
    request: &DecodeRequest<'_>,
    (main, scoping): (&Program<'_>, &Scoping),
    result: &UnitResult,
) -> bool {
    !request.only_called.is_empty()
        && result.as_ref().is_err_and(is_unproven_state)
        && !names_a_code_runner(main, scoping)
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
    improved.then_some((evaluator, result))
}
