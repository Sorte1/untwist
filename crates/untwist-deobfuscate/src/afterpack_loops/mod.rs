mod helpers;
mod rewrite;
mod settle;
mod sites;
mod template;
mod unused;

use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::Span;
use rustc_hash::FxHashMap;
use untwist_core::pass::{Cx, Interest, Pass};
use untwist_core::semantic::builtins::{scan, Builtins, Reliance};
use untwist_core::semantic::{has_module_syntax, scope_hazard};

use helpers::Known;
use rewrite::{call_of, Rewrite};
use sites::Site;

pub const PASS: &str = "restore-afterpack-loops";

const FIRST_INDEX: Reliance = Reliance {
    roots: &["Array", "Object"],
    members: &[("Array", true, &["0"]), ("Object", true, &["0"])],
};

#[derive(Default)]
pub struct RestoreAfterpackLoops;

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(RestoreAfterpackLoops)
}

struct Sites<'s> {
    scoping: &'s Scoping,
    known: &'s Known,
    found: FxHashMap<Span, Site>,
}

impl<'a> Visit<'a> for Sites<'_> {
    fn visit_statement(&mut self, it: &Statement<'a>) {
        if let Some(call) = call_of(it) {
            if let Some(site) = sites::site(call, self.known, self.scoping) {
                self.found.insert(call.span, site);
            }
        }
        walk::walk_statement(self, it);
    }
}

fn first_index_intact(program: &Program<'_>, scoping: &Scoping) -> bool {
    scan(
        program,
        scoping,
        has_module_syntax(program),
        false,
        &FIRST_INDEX,
    )
    .verdict
        == Builtins::Intact
}

fn sites(program: &Program<'_>, scoping: &Scoping) -> (FxHashMap<Span, Site>, Known) {
    let known = helpers::known(program, scoping);
    if known.helpers.is_empty() {
        return (FxHashMap::default(), known);
    }
    let mut sites = Sites {
        scoping,
        known: &known,
        found: FxHashMap::default(),
    };
    sites.visit_program(program);
    (sites.found, known)
}

impl<'a> Pass<'a> for RestoreAfterpackLoops {
    fn name(&self) -> &'static str {
        PASS
    }

    fn interest(&self) -> Interest {
        Interest::EXIT_PROGRAM
    }

    fn exit_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        if scope_hazard(cx.scoping()).is_some() {
            return;
        }
        let (found, known) = sites(program, cx.scoping());
        if found.is_empty() {
            return;
        }
        if !cx.opts.unsafe_transforms && !first_index_intact(program, cx.scoping()) {
            return;
        }
        let mut rewrite = Rewrite::new(cx, found);
        rewrite.visit_program(program);
        if rewrite.changes == 0 {
            return;
        }
        let spans = unused::unused(program, cx.scoping(), &known.declarators);
        let mut drop = unused::Drop {
            cx,
            spans,
            changes: 0,
        };
        drop.visit_program(program);
        cx.changed_by(rewrite.changes + drop.changes);
        *cx.scoping_mut() = untwist_core::semantic::build_scoping(program).scoping;
        cx.binding_moved();
    }
}
