mod attempt;
mod build;
mod entry;
mod install;
mod lifted;
mod rewrite;
mod shape;
mod structure;
mod value;
mod walk;

use oxc_ast::ast::*;
use oxc_ast_visit::VisitJs;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::pass::{Cx, Interest, Pass};
use untwist_core::semantic::builtins::Reliance;
use untwist_core::semantic::{has_module_syntax, may_call_eval};

use self::attempt::{attempt, nested, Kept};
use self::build::{Context, Plan};
use self::entry::Finder;
use self::shape::{helpers, root, Helpers};
use super::literal_moves::settle_literal_arrays;
use super::masking::unmask;
use super::names::names;
use super::pack::unpack_globals;
use super::refs::{scan, shared_elsewhere, Refs};
use super::resolution::Spans;
use super::scrambler::unscramble;

pub const PASS: &str = "undo-js-confuser-cff";

pub(super) const HINTS: [&str; 3] = ["2654435769", "0x9e3779b9", "0x9E3779B9"];

static RELIED_ON: Reliance = Reliance {
    roots: &["Array", "String", "Symbol", "Object"],
    members: &[],
};

#[derive(Default)]
pub struct UndoCff {
    undone: bool,
    named: bool,
    settled: bool,
    inert: bool,
    normalised: bool,
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(UndoCff::default())
}

struct Analysis {
    spans: Spans,
    plans: Vec<Plan>,
    helpers: Option<Helpers>,
    remove_helpers: bool,
    notes: Vec<String>,
    skip: Vec<SymbolId>,
    used: FxHashSet<String>,
    root: (Span, bool),
}

fn used_names(scoping: &Scoping, refs: &Refs<'_>) -> FxHashSet<String> {
    scoping
        .symbol_names()
        .map(str::to_string)
        .chain(
            refs.all
                .iter()
                .filter(|(r, _)| r.symbol.is_none())
                .map(|(_, n)| n.to_string()),
        )
        .collect()
}

fn sum_shaped(statement: &Statement<'_>) -> bool {
    let Statement::FunctionDeclaration(function) = statement else {
        return false;
    };
    function.params.items.len() == 1
        && function.body.as_ref().is_some_and(|body| {
            matches!(
                body.statements.as_slice(),
                [Statement::ForStatement(_), Statement::ReturnStatement(_)]
            )
        })
}

fn analyse(program: &Program<'_>, scoping: &Scoping, nested_root: bool) -> Analysis {
    let mut analysis = Analysis {
        spans: Spans::default(),
        plans: Vec::new(),
        helpers: None,
        remove_helpers: false,
        notes: Vec::new(),
        skip: Vec::new(),
        used: FxHashSet::default(),
        root: (program.span, false),
    };
    let root = root(program);
    if has_module_syntax(program)
        || !HINTS
            .iter()
            .any(|h| untwist_core::text::contains(program.source_text, h))
        || !root.body.iter().any(sum_shaped)
    {
        return analysis;
    }
    let refs = scan(program, scoping);
    let names = names(program, scoping);
    let Some(found) = helpers(root.body, (&refs, scoping, &names)) else {
        return analysis;
    };
    let note = |reason: &str| format!("js-confuser control flow flattening kept: {reason}");
    if refs.has_with || may_call_eval(scoping) {
        analysis
            .notes
            .push(note("the program has a with statement or may call eval"));
        return analysis;
    }
    let spans: Spans = refs
        .all
        .iter()
        .filter_map(|(r, _)| Some((r.span, r.symbol?)))
        .collect();
    let mut finder = Finder {
        scoping,
        spans: &spans,
        refs: &refs,
        helpers: &found,
        plans: Vec::new(),
        mains: Vec::new(),
        notes: Vec::new(),
        extras: Vec::new(),
        root: root.span,
    };
    finder.visit_program(program);
    let mains = finder.mains.clone();
    let plans: Vec<Plan> = finder
        .plans
        .into_iter()
        .filter(|plan| {
            !mains.iter().any(|(m, scope)| {
                *m != plan.main_statement
                    && scoping
                        .scope_ancestors(*scope)
                        .skip(1)
                        .any(|a| a == plan.scope)
            })
        })
        .collect();
    analysis.notes.extend(finder.notes.iter().map(|r| note(r)));
    let all_done = plans.len() == mains.len();
    let top_mains: Vec<SymbolId> = plans
        .iter()
        .filter(|p| matches!(p.context, Context::Program))
        .map(|p| p.syms.main)
        .collect();
    if shared_elsewhere(program, scoping, nested_root, &found.symbols) {
        analysis
            .notes
            .push(note("another input names its helpers or their data"));
        return analysis;
    }
    analysis.remove_helpers = all_done;
    if shared_elsewhere(program, scoping, nested_root, &top_mains) {
        analysis
            .notes
            .push(note("another input names its main function"));
        return analysis;
    }
    analysis.skip = plans
        .iter()
        .flat_map(|p| {
            [p.syms.main, p.syms.states, p.syms.scope, p.syms.runtime]
                .into_iter()
                .chain(p.syms.arg)
        })
        .chain(found.symbols.iter().copied())
        .chain(found.noops.iter().copied())
        .chain(finder.extras)
        .collect();
    analysis.used = used_names(scoping, &refs);
    analysis.root = (root.span, root.packed);
    analysis.plans = plans;
    analysis.spans = spans;
    analysis.helpers = Some(found);
    analysis
}

fn note_stripped(cx: &mut Cx<'_, '_>, stripped: usize) {
    if stripped > 0 {
        cx.note(format!("{stripped} js-confuser tamper protection probe(s) and unused native-function check(s) the nested machines hid removed: the probe only hangs strict code and this code is sloppy"), None);
    }
}

impl<'a> Pass<'a> for UndoCff {
    fn name(&self) -> &'static str {
        PASS
    }

    fn interest(&self) -> Interest {
        Interest::ENTER_PROGRAM
    }

    fn reset(&mut self) {
        self.settled = self.inert;
    }

    fn enter_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        if !self.normalised {
            self.normalised = true;
            unpack_globals(program, cx);
            unscramble(program, cx);
            unmask(program, cx);
            self.named = untwist_core::text::contains(program.source_text, "__p_");
        }
        if self.undone || self.named {
            settle_literal_arrays(program, cx);
        }
        if self.settled {
            return;
        }
        self.settled = true;
        let analysis = analyse(program, cx.scoping(), cx.opts.nested_root);
        for note in &analysis.notes {
            cx.note(note.clone(), None);
        }
        if analysis.helpers.is_none() {
            self.inert = true;
            return;
        }
        if analysis.plans.is_empty() {
            return;
        }
        let outcome = match attempt(program, cx, &analysis, analysis.remove_helpers) {
            Err(Kept::Retry(_)) if analysis.remove_helpers => {
                attempt(program, cx, &analysis, false)
            }
            other => other,
        };
        let outcome = match outcome {
            Ok((p, s)) => Ok((p, s, analysis.plans.len())),
            Err(kept) if !cx.opts.unsafe_transforms && !analysis.remove_helpers => {
                match nested(program, cx, &analysis) {
                    Some(done) => {
                        note_stripped(cx, done.stripped);
                        Ok((done.program, done.scoping, done.undone))
                    }
                    None => Err(kept),
                }
            }
            Err(kept) => Err(kept),
        };
        let (trial, restored, applied) = match outcome {
            Ok(done) => done,
            Err(Kept::Final(reason) | Kept::Retry(reason)) => {
                cx.note(
                    format!("js-confuser control flow flattening kept: {reason}"),
                    None,
                );
                return;
            }
        };
        *program = trial;
        *cx.scoping_mut() = restored;
        cx.binding_moved();
        cx.changed_by(applied);
        self.undone = true;
        settle_literal_arrays(program, cx);
        cx.note(
            format!("{applied} js-confuser control flow flattening machine(s) undone"),
            None,
        );
    }
}

pub(super) fn root_body<'k, 'a>(program: &'k Program<'a>) -> &'k [Statement<'a>] {
    root(program).body
}
