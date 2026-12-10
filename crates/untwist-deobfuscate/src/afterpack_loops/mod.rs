mod helpers;
mod proof;
mod rewrite;
mod settle;
mod sites;
mod template;
mod unused;

use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_span::Span;
use rustc_hash::FxHashMap;
use untwist_core::pass::{Cx, Interest, Pass};
use untwist_core::semantic::scope_hazard;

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

fn sites(program: &Program<'_>, scoping: &Scoping) -> (FxHashMap<Span, Site>, Known) {
    let known = helpers::known(program, scoping);
    let mut found = FxHashMap::default();
    if known.helpers.is_empty() {
        return (found, known);
    }
    let mut statement = |it: &Statement<'_>| {
        if let Some(call) = call_of(it) {
            if let Some(site) = sites::site(call, &known, scoping) {
                found.insert(call.span, site);
            }
        }
    };
    Hooks {
        statement: Some(&mut statement),
        ..Hooks::default()
    }
    .visit_program(program);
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
