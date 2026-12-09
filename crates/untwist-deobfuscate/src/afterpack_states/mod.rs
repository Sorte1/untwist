mod machine;
mod rewrite;

use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::VisitMut;
use untwist_core::pass::{Cx, Interest, Pass};
use untwist_core::semantic::scope_hazard;

use rewrite::Rewrite;

pub const PASS: &str = "unflatten-afterpack-states";

#[derive(Default)]
pub struct UnflattenAfterpackStates {
    seen: bool,
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(UnflattenAfterpackStates::default())
}

impl<'a> Pass<'a> for UnflattenAfterpackStates {
    fn name(&self) -> &'static str {
        PASS
    }

    fn interest(&self) -> Interest {
        Interest::ENTER_PROGRAM
            .union(Interest::ENTER_STATEMENTS)
            .union(Interest::EXIT_PROGRAM)
    }

    fn enter_program(&mut self, _program: &mut Program<'a>, _cx: &mut Cx<'a, '_>) {
        self.seen = false;
    }

    fn enter_statements(&mut self, node: &mut AVec<'a, Statement<'a>>, _cx: &mut Cx<'a, '_>) {
        self.seen = self.seen || node.iter().any(machine::candidate);
    }

    fn exit_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        if !self.seen || scope_hazard(cx.scoping()).is_some() {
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
