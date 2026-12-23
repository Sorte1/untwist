mod envelope;
mod flat;
mod flat_plan;
mod helpers;
mod plan;
mod rewrite;
mod sandbox;
mod view;

pub(crate) use helpers::simplify as simplify_builtin_helpers;
pub(crate) use view::{built_ins_unpatched, iterable_spreads};

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use untwist_core::pass::{Cx, Interest, Pass};
use untwist_core::semantic::{assumed_hazard, has_module_syntax, program_is_strict, scope_hazard};

pub const PASS: &str = "decode-afterpack-strings";

thread_local! {
    static DECODED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn decoded() -> bool {
    DECODED.with(std::cell::Cell::get)
}

pub(crate) fn forget_decoded() {
    DECODED.with(|decoded| decoded.set(false));
}

const KEPT_SAFE: &str = "AfterPack strings kept: the program, once decoded, may patch a built-in its string decoders read when they run";
const KEPT_GLOBAL: &str = "AfterPack global parameter kept: the program may patch a built-in or rebind globalThis, so the parameter is not shown to be the global object";

#[derive(Default)]
pub struct DecodeAfterpack {
    settled: bool,
    flat: bool,
    refolded: bool,
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(DecodeAfterpack::default())
}

fn hazardous(program: &Program<'_>, scoping: &Scoping) -> bool {
    has_module_syntax(program)
        || scope_hazard(scoping)
            .or_else(|| assumed_hazard(scoping))
            .is_some()
}

fn decode_flat<'a>(program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
    if scope_hazard(cx.scoping())
        .or_else(|| assumed_hazard(cx.scoping()))
        .is_some()
    {
        return;
    }
    let Some(late) = crate::afterpack_module::Late::of(program, cx.scoping()) else {
        return;
    };
    let Some(found) = flat::find(program, cx.scoping()) else {
        return;
    };
    let unsafe_lane = cx.opts.unsafe_transforms;
    let Some(plan) = flat_plan::plan(program, &found, cx.scoping(), unsafe_lane, &late) else {
        return;
    };
    if !unsafe_lane && !flat_plan::intact_once_decoded(program, cx.scoping(), &plan) {
        cx.note(KEPT_SAFE, None);
        return;
    }
    let changes = flat_plan::rewrite(program, cx, &plan);
    if changes > 0 {
        DECODED.with(|decoded| decoded.set(true));
    }
    cx.changed_by(changes);
    *cx.scoping_mut() = untwist_core::semantic::build_scoping(program).scoping;
    cx.binding_moved();
}

impl<'a> Pass<'a> for DecodeAfterpack {
    fn name(&self) -> &'static str {
        PASS
    }

    fn interest(&self) -> Interest {
        Interest::ENTER_PROGRAM
    }

    fn enter_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        if !cx.is_program_unchanged_this_traversal() {
            return;
        }
        if self.settled {
            if self.flat && !self.refolded && crate::afterpack_opaque::folded() {
                self.refolded = true;
                decode_flat(program, cx);
            }
            return;
        }
        let Some(envelope) = envelope::find(program, cx.scoping()) else {
            self.settled = !envelope::may_unwrap_later(program);
            if self.settled {
                self.flat = true;
                decode_flat(program, cx);
            }
            return;
        };
        self.settled = true;
        if hazardous(program, cx.scoping()) {
            return;
        }
        let strict = program_is_strict(program);
        let lane = plan::Lane {
            strict,
            unsafe_lane: cx.opts.unsafe_transforms,
        };
        let Some(plan) = plan::plan(program, &envelope, cx.scoping(), lane) else {
            return;
        };
        if !cx.opts.unsafe_transforms && !view::intact_once_decoded(program, cx.scoping(), &plan) {
            let kept = if envelope.decoders.is_some() {
                KEPT_SAFE
            } else {
                KEPT_GLOBAL
            };
            cx.note(kept, None);
            return;
        }
        let rewritten = rewrite::rewrite(program, cx, &plan);
        if rewritten.changes > 0 {
            DECODED.with(|decoded| decoded.set(true));
        }
        cx.changed_by(rewritten.changes);
        if rewritten.unwrapped {
            *cx.scoping_mut() = untwist_core::semantic::build_scoping(program).scoping;
            cx.binding_moved();
        }
    }
}
