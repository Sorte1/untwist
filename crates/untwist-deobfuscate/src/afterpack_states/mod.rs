mod machine;
mod rewrite;

use oxc_ast::ast::*;
use oxc_ast_visit::VisitMut;
use untwist_core::pass::{Cx, Interest, Pass};
use untwist_core::semantic::scope_hazard;

use rewrite::Rewrite;

pub const PASS: &str = "unflatten-afterpack-states";

const GLOBAL: &str = "globalThis";

#[derive(Default)]
pub struct UnflattenAfterpackStates {
    settled: bool,
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(UnflattenAfterpackStates::default())
}

impl<'a> Pass<'a> for UnflattenAfterpackStates {
    fn name(&self) -> &'static str {
        PASS
    }

    fn interest(&self) -> Interest {
        Interest::EXIT_PROGRAM
    }

    fn exit_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        if self.settled {
            return;
        }
        self.settled = true;
        let named = cx
            .scoping()
            .root_unresolved_references()
            .contains_key(GLOBAL);
        if !named || scope_hazard(cx.scoping()).is_some() {
            return;
        }
        let machines = machine::find(program, cx.scoping());
        if machines.is_empty() {
            return;
        }
        let mut rewrite = Rewrite::new(cx, machines);
        rewrite.visit_program(program);
        if rewrite.changes == 0 {
            return;
        }
        cx.changed_by(rewrite.changes);
        *cx.scoping_mut() = untwist_core::semantic::build_scoping(program).scoping;
        cx.binding_moved();
    }
}
