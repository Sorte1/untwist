mod helpers;
mod order;
mod proof;
mod returning;
mod rewrite;
mod settle;
mod sites;
mod template;
mod unused;
mod unwrap;

use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::{Cx, Interest, Pass};
use untwist_core::semantic::scope_hazard;

use crate::bindings::resolved_symbol;
use crate::hooked::Hooks;

use helpers::Known;
use rewrite::{call_of, Rewrite};
use sites::Site;

pub const PASS: &str = "restore-afterpack-loops";

#[derive(Default)]
pub struct RestoreAfterpackLoops {
    settled: bool,
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(RestoreAfterpackLoops::default())
}

fn declarators(
    call: &CallExpression<'_>,
    site: &Site,
    known: &Known,
    scoping: &Scoping,
) -> Option<Vec<Span>> {
    let helper = resolved_symbol(sites::helper_callee(call)?, scoping)?;
    let sentinels = site.sentinels;
    [helper, sentinels.undefined, sentinels.skip, sentinels.stop]
        .iter()
        .map(|symbol| known.declarators.get(symbol).copied())
        .collect()
}

fn sites(program: &Program<'_>, scoping: &Scoping) -> (FxHashMap<Span, Site>, Known) {
    let known = helpers::known(program, scoping);
    let mut found = FxHashMap::default();
    if known.helpers.is_empty() {
        return (found, known);
    }
    let order = order::order(program, scoping);
    let mut repeated = FxHashSet::default();
    let mut take = |call: &CallExpression<'_>, boxed: Option<SymbolId>| {
        let Some(site) = sites::site(call, &known, scoping, boxed.is_some()) else {
            return;
        };
        let undefined = boxed.is_none_or(|symbol| symbol == site.sentinels.undefined);
        let placed = declarators(call, &site, &known, scoping)
            .is_some_and(|spans| order.initialised(call.span, &spans));
        if undefined && placed && found.insert(call.span, site).is_some() {
            repeated.insert(call.span);
        }
    };
    let mut statements = |it: &AVec<'_, Statement<'_>>| {
        for (index, statement) in it.iter().enumerate() {
            if let Some(call) = call_of(statement) {
                take(call, None);
            }
            let guard = it.get(index + 1);
            if let Some((call, undefined)) =
                guard.and_then(|guard| returning::returned(statement, guard, scoping))
            {
                take(call, Some(undefined));
            }
        }
    };
    Hooks {
        statements: Some(&mut statements),
        ..Hooks::default()
    }
    .visit_program(program);
    found.retain(|span, _| !repeated.contains(span));
    (found, known)
}

impl<'a> Pass<'a> for RestoreAfterpackLoops {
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
        let afterpack = crate::afterpack::decoded() || crate::afterpack_opaque::folded();
        if !afterpack || scope_hazard(cx.scoping()).is_some() {
            return;
        }
        let unwrapped = unwrap::unwrap(program, cx);
        if unwrapped > 0 {
            cx.changed_by(unwrapped);
            *cx.scoping_mut() = untwist_core::semantic::build_scoping(program).scoping;
            cx.binding_moved();
        }
        let (found, known) = sites(program, cx.scoping());
        if found.is_empty() {
            return;
        }
        if !cx.opts.unsafe_transforms && !proof::first_index_intact(program, cx.scoping()) {
            return;
        }
        let changes = Rewrite::new(cx, found).run(program);
        if changes == 0 {
            return;
        }
        let spans = unused::unused(program, cx.scoping(), &known.declarators);
        let dropped = unused::drop(program, cx, &spans);
        cx.changed_by(changes + dropped);
        *cx.scoping_mut() = untwist_core::semantic::build_scoping(program).scoping;
        cx.binding_moved();
    }
}
