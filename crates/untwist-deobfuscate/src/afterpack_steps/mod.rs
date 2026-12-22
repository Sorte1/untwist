mod copies;
mod counter;
mod key;
mod rewrite;
mod sites;

use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::VisitMut;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::{Cx, Interest, Pass};
use untwist_core::semantic::{scope_hazard, AnnexBWrites};

use crate::callable::{Callee, Lane};
use crate::error_text::ErrorText;
use crate::iterable_spreads::spreads_a_copy_chain;
use counter::Counter;
use rewrite::Rewrite;

pub const PASS: &str = "remove-afterpack-steps";

#[derive(Default)]
pub struct RemoveAfterpackSteps {
    counters: Vec<Counter>,
    chains_left: bool,
    module: bool,
    runs_first: bool,
    exported: FxHashSet<SymbolId>,
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(RemoveAfterpackSteps::default())
}

fn rewrite<'a>(program: &mut Program<'a>, cx: &Cx<'a, '_>, counters: &[Counter]) -> usize {
    let wanted: FxHashSet<_> = counters.iter().map(|counter| counter.step).collect();
    let values = FxHashMap::default();
    let unsafe_lane = cx.opts.unsafe_transforms;
    let proven = (!unsafe_lane)
        .then(|| crate::afterpack::iterable_spreads(program, cx.scoping()))
        .flatten();
    let lane = Lane {
        built_ins_intact: unsafe_lane || proven.is_some(),
        unsafe_lane,
    };
    let callee = Callee::with_built_ins(program, cx.scoping(), &values, lane);
    let iterables = proven.unwrap_or_default();
    let printed = ErrorText::of_iterables(program, &callee, false, &iterables);
    let droppable = sites::droppable(program, cx.scoping(), &wanted, &printed);
    let chains = ErrorText::of_iterables(program, &callee, unsafe_lane, &iterables);
    let mut rewrite = Rewrite::new(cx, true, printed, chains);
    for counter in counters {
        if droppable.partly.contains(&counter.step) {
            rewrite.partial.insert(counter.step);
        }
        if !droppable.wholly.contains(&counter.step) {
            continue;
        }
        rewrite.steps.insert(counter.step);
        rewrite.declarators.extend(counter.declarators);
    }
    rewrite.visit_program(program);
    rewrite.changes
}

fn unshared(counters: Vec<Counter>, program: &Program<'_>, cx: &Cx<'_, '_>) -> Vec<Counter> {
    if counters.is_empty() {
        return counters;
    }
    let writes = AnnexBWrites::of(program, cx.scoping());
    counters
        .into_iter()
        .filter(|counter| !writes.may_write(counter.step) && !writes.may_write(counter.count))
        .collect()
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

    fn enter_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        self.counters.clear();
        self.runs_first = program.source_type.is_module()
            && program
                .body
                .iter()
                .all(crate::afterpack_module::builtin_request);
        self.exported = crate::afterpack_module::exported_symbols(program, cx.scoping());
    }

    fn enter_statements(&mut self, node: &mut AVec<'a, Statement<'a>>, cx: &mut Cx<'a, '_>) {
        let root = counter::Root {
            runs_first: self.runs_first,
            exported: &self.exported,
        };
        if let Some(counter) = counter::find(node, cx.scoping(), cx.current_scope_id(), &root) {
            self.counters.push(counter);
        }
    }

    fn exit_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        let counters = std::mem::take(&mut self.counters);
        if (counters.is_empty() && !self.chains_left) || scope_hazard(cx.scoping()).is_some() {
            return;
        }
        let counters = unshared(counters, program, cx);
        if counters.is_empty() && !self.chains_left {
            return;
        }
        let changes = rewrite(program, cx, &counters);
        self.chains_left = !cx.opts.unsafe_transforms && spreads_a_copy_chain(program);
        if changes == 0 {
            return;
        }
        cx.changed_by(changes);
        *cx.scoping_mut() = untwist_core::semantic::build_scoping(program).scoping;
        cx.binding_moved();
    }
}
