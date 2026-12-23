mod late;
mod numeric;
mod plan;
mod predicate;
mod prelude;
mod remove;
mod settle;
mod uses;

use oxc_ast::ast::*;
use oxc_ast_visit::VisitMut;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::{Cx, Interest, Pass};
use untwist_core::semantic::builtins::{
    patched_by_another_input, scan_outside, Builtins, Reliance,
};
use untwist_core::semantic::{has_module_syntax, scope_hazard};

use crate::callable::{Callee, Lane};
use crate::error_text::ErrorText;
use plan::Plan;
use prelude::Prelude;
use remove::Remove;
use settle::Settle;
use untwist_eval::fold::Const;
use uses::Uses;

pub const PASS: &str = "fold-afterpack-opaque";

thread_local! {
    static FOLDED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn folded() -> bool {
    FOLDED.with(std::cell::Cell::get)
}

pub(crate) fn forget_folded() {
    FOLDED.with(|folded| folded.set(false));
}

const GLOBAL_OBJECT: Reliance = Reliance {
    roots: &[numeric::GLOBAL],
    members: &[(numeric::GLOBAL, false, &[numeric::GLOBAL])],
};

#[derive(Default)]
pub struct FoldAfterpackOpaque {
    settled: bool,
    before_decode: bool,
    rerun: bool,
    module_tries: u8,
    folded_once: bool,
}

const MODULE_TRIES: u8 = 4;

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(FoldAfterpackOpaque::default())
}

fn names_the_global(scoping: &Scoping) -> bool {
    scoping
        .root_unresolved_references()
        .contains_key(numeric::GLOBAL)
}

fn owners(preludes: &[Prelude]) -> FxHashMap<SymbolId, usize> {
    preludes
        .iter()
        .enumerate()
        .flat_map(|(index, prelude)| prelude.values.keys().map(move |symbol| (*symbol, index)))
        .collect()
}

fn global_intact(
    program: &Program<'_>,
    scoping: &Scoping,
    module: bool,
    preludes: &[Prelude],
) -> bool {
    let skipped: FxHashSet<_> = preludes
        .iter()
        .flat_map(|prelude| prelude.statements.iter().copied())
        .collect();
    scan_outside(program, scoping, module, &GLOBAL_OBJECT, &skipped) == Builtins::Intact
}

fn proven(program: &Program<'_>, scoping: &Scoping, mut preludes: Vec<Prelude>) -> Vec<Prelude> {
    if patched_by_another_input(&GLOBAL_OBJECT) {
        return Vec::new();
    }
    let module = has_module_syntax(program) || program.source_type.is_module();
    let first = (!module).then(|| prelude::runs_first(program)).flatten();
    let all_first = preludes.iter().all(|prelude| Some(prelude.scope) == first);
    if !all_first && !global_intact(program, scoping, module, &preludes) {
        preludes.retain(|prelude| Some(prelude.scope) == first);
    }
    preludes
}

struct Known {
    preludes: Vec<Prelude>,
    owners: FxHashMap<SymbolId, usize>,
    uses: Uses,
    folded: FxHashMap<SymbolId, Const>,
}

fn known(program: &Program<'_>, scoping: &Scoping, unsafe_lane: bool) -> Option<Known> {
    let mut preludes = prelude::find(program, scoping);
    if program.source_type.is_module() {
        preludes.extend(late::find(program, scoping));
    }
    if !unsafe_lane && !preludes.is_empty() {
        preludes = proven(program, scoping, preludes);
    }
    if preludes.is_empty() {
        return None;
    }
    let owners = owners(&preludes);
    let pieces: Vec<_> = preludes.iter().map(|p| p.pieces.clone()).collect();
    let uses = uses::scan(program, scoping, &owners, &pieces);
    let folded = plan::foldable(&preludes, &uses, false);
    Some(Known {
        preludes,
        owners,
        uses,
        folded,
    })
}

pub(crate) fn known_values(
    program: &Program<'_>,
    scoping: &Scoping,
    unsafe_lane: bool,
) -> FxHashMap<SymbolId, Const> {
    known(program, scoping, unsafe_lane)
        .map(|known| known.folded)
        .unwrap_or_default()
}

pub(crate) fn known_reads(program: &Program<'_>, scoping: &Scoping) -> FxHashMap<Span, Const> {
    let Some(Known { uses, folded, .. }) = known(program, scoping, false) else {
        return FxHashMap::default();
    };
    let mut found = FxHashMap::default();
    for (symbol, value) in &folded {
        for read in uses.reads.get(symbol).into_iter().flatten() {
            if read.piece.is_none() {
                found.insert(read.span, value.clone());
            }
        }
    }
    found
}

fn analyse(program: &Program<'_>, scoping: &Scoping, unsafe_lane: bool) -> Option<Plan> {
    let Known {
        preludes,
        owners,
        mut uses,
        folded,
    } = known(program, scoping, unsafe_lane)?;
    let early = late::classify(program, scoping, &preludes, &owners, &mut uses);
    let mut values = plan::foldable(&preludes, &uses, true);
    values.extend(folded);
    let lane = Lane {
        built_ins_intact: unsafe_lane || crate::afterpack::built_ins_unpatched(program, scoping),
        unsafe_lane,
    };
    let callee = Callee::with_built_ins(program, scoping, &values, lane);
    let printed = ErrorText::of(program, &callee);
    let quoted = unsafe_lane.then(|| ErrorText::of_machinery(program, &callee, true));
    let tests = quoted
        .as_ref()
        .map(|_| uses::opaque_tests(program, scoping, &values))
        .unwrap_or_default();
    uses.mark_printed(&printed, quoted.as_ref(), &tests);
    let early = early.settle(&printed, &mut uses);
    let folded = plan::foldable(&preludes, &uses, true);
    let mut plan = plan::plan(&preludes, &uses, &owners, folded);
    plan.reads.extend(early);
    plan.callees = quoted
        .as_ref()
        .unwrap_or(&printed)
        .callable_logicals()
        .clone();
    Some(plan)
}

fn rewrite<'a>(program: &mut Program<'a>, cx: &mut Cx<'a, '_>, plan: &Plan) -> usize {
    let reads: FxHashMap<_, _> = plan.reads.iter().cloned().collect();
    let wanted = reads.len();
    let mut settle = Settle::new(cx, reads, &plan.callees, cx.opts.unsafe_transforms);
    settle.visit_program(program);
    let changes = settle.replaced + settle.folded;
    if settle.replaced != wanted {
        return changes;
    }
    let mut remove = Remove::new(cx, &plan.removed);
    remove.visit_program(program);
    changes + remove.changes
}

impl FoldAfterpackOpaque {
    fn runs_now(&mut self) -> bool {
        let decoded = crate::afterpack::decoded();
        if !self.settled {
            self.settled = true;
            self.before_decode = !decoded;
            return true;
        }
        let again = self.before_decode && decoded && !self.rerun;
        self.rerun |= again;
        again
    }
}

impl<'a> Pass<'a> for FoldAfterpackOpaque {
    fn name(&self) -> &'static str {
        PASS
    }

    fn interest(&self) -> Interest {
        Interest::EXIT_PROGRAM
    }

    fn exit_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        let retry = program.source_type.is_module()
            && !self.folded_once
            && self.module_tries < MODULE_TRIES;
        if !self.runs_now() && !retry {
            return;
        }
        self.module_tries += 1;
        if !names_the_global(cx.scoping()) || scope_hazard(cx.scoping()).is_some() {
            return;
        }
        let Some(plan) = analyse(program, cx.scoping(), cx.opts.unsafe_transforms) else {
            return;
        };
        let changes = rewrite(program, cx, &plan);
        if changes == 0 {
            return;
        }
        self.folded_once = true;
        FOLDED.with(|folded| folded.set(true));
        cx.changed_by(changes);
        *cx.scoping_mut() = untwist_core::semantic::build_scoping(program).scoping;
        cx.binding_moved();
    }
}
