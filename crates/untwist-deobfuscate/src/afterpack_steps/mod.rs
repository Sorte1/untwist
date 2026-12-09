mod copies;
mod counter;
mod rewrite;
mod sites;

use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::VisitMut;
use rustc_hash::FxHashSet;
use untwist_core::pass::{Cx, Interest, Pass};
use untwist_core::semantic::scope_hazard;

use counter::Counter;
use rewrite::Rewrite;

pub const PASS: &str = "remove-afterpack-steps";

#[derive(Default)]
pub struct RemoveAfterpackSteps {
    counters: Vec<Counter>,
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(RemoveAfterpackSteps::default())
}

fn rewrite<'a>(program: &mut Program<'a>, cx: &Cx<'a, '_>, counters: &[Counter]) -> usize {
    let wanted: FxHashSet<_> = counters.iter().map(|counter| counter.step).collect();
    let removable = sites::removable(program, cx.scoping(), &wanted);
    let mut rewrite = Rewrite::new(cx, true);
    for counter in counters.iter().filter(|c| removable.contains(&c.step)) {
        rewrite.steps.insert(counter.step);
        rewrite.declarators.extend(counter.declarators);
    }
    rewrite.visit_program(program);
    rewrite.changes
}

impl<'a> Pass<'a> for RemoveAfterpackSteps {
    fn name(&self) -> &'static str {
        PASS
    }

    fn interest(&self) -> Interest {
        Interest::ENTER_PROGRAM
            .union(Interest::ENTER_STATEMENTS)
            .union(Interest::EXIT_PROGRAM)
    }

    fn enter_program(&mut self, _program: &mut Program<'a>, _cx: &mut Cx<'a, '_>) {
        self.counters.clear();
    }

    fn enter_statements(&mut self, node: &mut AVec<'a, Statement<'a>>, cx: &mut Cx<'a, '_>) {
        if let Some(counter) = counter::find(node, cx.scoping(), cx.current_scope_id()) {
            self.counters.push(counter);
        }
    }

    fn exit_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        let counters = std::mem::take(&mut self.counters);
        if counters.is_empty() || scope_hazard(cx.scoping()).is_some() {
            return;
        }
        let changes = rewrite(program, cx, &counters);
        if changes == 0 {
            return;
        }
        cx.changed_by(changes);
        *cx.scoping_mut() = untwist_core::semantic::build_scoping(program).scoping;
        cx.binding_moved();
    }
}
