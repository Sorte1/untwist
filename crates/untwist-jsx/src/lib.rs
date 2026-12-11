mod audit;
pub mod automatic;
pub(crate) mod build;
pub mod classic;
mod common;
mod gate;
pub mod notes;
mod order;
pub(crate) mod pragma;
pub(crate) mod uid;

use oxc_allocator::Allocator;
use oxc_ast::ast::Program;
use untwist_core::pass::{
    replayed_report, run_to_fixpoint, PassCtor, PassGroup, PassOptions, RunReport,
};
use untwist_core::semantic::Semantics;

pub use audit::audit_jsx_for_tests;
pub use gate::{gate_off_for_tests, plannable, wrong_gate_for_tests};

pub const JSX_ORDER: &[&str] = &[classic::PASS, automatic::PASS];

pub fn jsx_ctors<'a>() -> Vec<PassCtor<'a>> {
    vec![classic::boxed, automatic::boxed]
}

pub fn run_jsx<'a>(
    alloc: &'a Allocator,
    program: &mut Program<'a>,
    sem: Semantics,
    opts: &PassOptions,
) -> (Semantics, RunReport) {
    let mut group = PassGroup::from_ctors(&jsx_ctors(), opts.clone());
    if group.pass_names().is_empty()
        || gate::gate_off()
        || plannable(program, &sem.scoping, opts.extended)
    {
        return run_to_fixpoint(alloc, program, sem, &mut group);
    }
    if audit::auditing() {
        let (sem, report) = run_to_fixpoint(alloc, program, sem, &mut group);
        audit::check(&report);
        return (sem, report);
    }
    (sem, replayed_report(&group, Vec::new()))
}
