use oxc_ast::ast::{CallExpression, Program};
use untwist_core::visit_js::{walk_js, VisitJs};
use untwist_eval::decode::{is_thrown_call, is_unproven_state, DecoderProgram, InterpEvaluator};
use untwist_eval::rotation::RotationMemo;

use super::budget::InputHeap;
use super::UnitResult;
use crate::bridge::DecodeRequest;
use crate::layers::scope::is_direct_eval;

#[derive(Default)]
struct DirectEvals {
    found: bool,
}

impl<'a> VisitJs<'a> for DirectEvals {
    untwist_core::hooks!(visit_call_expression);

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.found |= !it.optional && is_direct_eval(&it.callee);
        walk_js::walk_call_expression(self, it);
    }
}

fn has_a_direct_eval(program: &Program<'_>) -> bool {
    let mut evals = DirectEvals::default();
    evals.visit_program(program);
    evals.found
}

pub(super) fn is_worth_trying(
    (request, main): (&DecodeRequest<'_>, &Program<'_>),
    result: &UnitResult,
) -> bool {
    !request.only_called.is_empty()
        && result.as_ref().is_err_and(is_unproven_state)
        && !has_a_direct_eval(main)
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
