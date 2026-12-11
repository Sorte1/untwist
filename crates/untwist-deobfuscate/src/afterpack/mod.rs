mod envelope;
mod helpers;
mod plan;
mod rewrite;
mod sandbox;
mod view;

pub(crate) use helpers::simplify as simplify_builtin_helpers;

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

#[derive(Default)]
pub struct DecodeAfterpack {
    settled: bool,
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

impl<'a> Pass<'a> for DecodeAfterpack {
    fn name(&self) -> &'static str {
        PASS
    }

    fn interest(&self) -> Interest {
        Interest::ENTER_PROGRAM
    }

    fn enter_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        if self.settled || !cx.is_program_unchanged_this_traversal() {
            return;
        }
        let Some(envelope) = envelope::find(program, cx.scoping()) else {
            self.settled = !envelope::may_unwrap_later(program);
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
            cx.note(KEPT_SAFE, None);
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
