mod envelope;
mod plan;
mod rewrite;
mod sandbox;
mod view;

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use untwist_core::pass::{Cx, Interest, Pass};
use untwist_core::semantic::{assumed_hazard, has_module_syntax, program_is_strict, scope_hazard};

use plan::Plan;

pub const PASS: &str = "decode-afterpack-strings";

const KEPT_SAFE: &str = "AfterPack strings kept: the program, once decoded, may patch a built-in its string decoders read when they run";

#[derive(Default)]
pub struct DecodeAfterpack {
    settled: bool,
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(DecodeAfterpack::default())
}

fn analyse(program: &Program<'_>, scoping: &Scoping) -> Option<Plan> {
    let envelope = envelope::find(program, scoping)?;
    plan::plan(&envelope, scoping, program_is_strict(program))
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
        self.settled = true;
        if hazardous(program, cx.scoping()) {
            return;
        }
        let Some(plan) = analyse(program, cx.scoping()) else {
            return;
        };
        if !cx.opts.unsafe_transforms && !view::intact_once_decoded(program, cx.scoping(), &plan) {
            cx.note(KEPT_SAFE, None);
            return;
        }
        let Some(changes) = rewrite::rewrite(program, cx, &plan) else {
            return;
        };
        cx.changed_by(changes);
        if plan.unwrap {
            *cx.scoping_mut() = untwist_core::semantic::build_scoping(program).scoping;
            cx.binding_moved();
        }
    }
}
