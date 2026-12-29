use oxc_ast::ast::{ArrowFunctionExpression, Expression, Function};
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::FxHashSet;
use siphasher::sip128::{Hasher128, SipHasher13};
use untwist_core::ast_util::js_text::js_text;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::super::{Call, DecoderProgram};
use super::{arguments_keyed, MachineryDigest, Start, UnitKey};
use crate::rotation::{hash_decoders, hash_function, hash_rotator, hash_span, hash_text, Feed};
use crate::source::compact_expression;

struct FunctionSpans<'h> {
    hasher: &'h mut SipHasher13,
}

impl<'a> VisitJs<'a> for FunctionSpans<'_> {
    untwist_core::hooks!(visit_function, visit_arrow_function_expression);

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        hash_span(self.hasher, it.span);
        walk_js::walk_function(self, it, flags);
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        hash_span(self.hasher, it.span);
        walk_js::walk_arrow_function_expression(self, it);
    }
}

fn hash_machinery(hasher: &mut SipHasher13, program: &DecoderProgram<'_>) {
    Feed::write(hasher, &(program.source_text.len() as u64).to_le_bytes());
    Feed::write(
        hasher,
        &[
            u8::from(program.strict),
            u8::from(program.is_effect_free),
            u8::from(program.loops_assumed_to_end),
        ],
    );
    hash_function(
        hasher,
        program.source_text,
        program.string_array.name,
        program.string_array.function,
    );
    hash_decoders(hasher, program);
    hash_rotator(hasher, program);
    let mut spans = FunctionSpans { hasher };
    for function in program.functions() {
        spans.visit_function(function, ScopeFlags::empty());
    }
    for expression in program.expressions() {
        spans.visit_expression(expression);
    }
}

fn hash_argument(hasher: &mut SipHasher13, argument: &Expression<'_>) {
    match argument {
        Expression::NumericLiteral(number) => {
            Feed::write(hasher, &[0u8]);
            Feed::write(hasher, &number.value.to_bits().to_le_bytes());
        }
        Expression::StringLiteral(text) => {
            Feed::write(hasher, &[1u8, u8::from(text.value.has_lone_surrogate())]);
            hash_text(hasher, &js_text(text.value));
        }
        other => {
            Feed::write(hasher, &[2u8]);
            hash_text(hasher, &compact_expression(other));
            FunctionSpans { hasher }.visit_expression(other);
        }
    }
}

fn hash_calls(hasher: &mut SipHasher13, calls: &[Call<'_>]) {
    Feed::write(hasher, &(calls.len() as u64).to_le_bytes());
    if !arguments_keyed() {
        return;
    }
    for call in calls {
        Feed::write(hasher, &(call.decoder as u64).to_le_bytes());
        Feed::write(hasher, &(call.arguments.len() as u64).to_le_bytes());
        for argument in &call.arguments {
            hash_argument(hasher, argument);
        }
    }
}

fn hash_start(hasher: &mut SipHasher13, start: &Start) {
    Feed::write(hasher, &start.steps_used.to_le_bytes());
    Feed::write(hasher, &start.steps_left.to_le_bytes());
    let Some((over, limit, live)) = start.heap else {
        Feed::write(hasher, &[0u8]);
        return;
    };
    Feed::write(hasher, &[1u8, u8::from(over)]);
    Feed::write(hasher, &limit.to_le_bytes());
    Feed::write(hasher, &live.to_le_bytes());
}

fn hash_escaped(hasher: &mut SipHasher13, escaped_decoders: &FxHashSet<usize>) {
    let mut escaped: Vec<usize> = escaped_decoders.iter().copied().collect();
    escaped.sort_unstable();
    Feed::write(hasher, &(escaped.len() as u64).to_le_bytes());
    for index in escaped {
        Feed::write(hasher, &(index as u64).to_le_bytes());
    }
}

pub(super) fn machinery_digest(program: &DecoderProgram<'_>) -> MachineryDigest {
    let mut hasher = SipHasher13::new();
    hash_machinery(&mut hasher, program);
    hasher.finish128().as_bytes()
}

pub(super) fn unit_key(
    start: &Start,
    machinery: &MachineryDigest,
    calls: &[Call<'_>],
    escaped_decoders: &FxHashSet<usize>,
) -> UnitKey {
    let mut hasher = SipHasher13::new();
    Feed::write(&mut hasher, machinery);
    hash_calls(&mut hasher, calls);
    hash_start(&mut hasher, start);
    hash_escaped(&mut hasher, escaped_decoders);
    Feed::write(
        &mut hasher,
        &[
            super::super::recipe_mode_tag(),
            u8::from(crate::native_body::enabled()),
        ],
    );
    hasher.finish128().as_bytes()
}
