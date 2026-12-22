use std::collections::BTreeSet;
use std::sync::OnceLock;

use oxc_allocator::{Allocator, CloneIn};
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;
use untwist_core::semantic::build_scoping;
use untwist_core::semantic::builtins::{unpatched_in_every_input, Members, Reliance};
use untwist_eval::fold::Const;

use super::envelope::chosen;
use super::helpers;
use super::plan::Plan;
use super::rewrite::{apply_edits, edits, unwrap};
use crate::bindings::resolved_symbol;
use crate::callable::trusted_globals;

const GLOBAL: &str = "globalThis";
const GLOBAL_KEYS: [&str; 8] = [
    "globalThis",
    "window",
    "self",
    "global",
    "top",
    "parent",
    "frames",
    "__proto__",
];

fn root_names() -> &'static [&'static str] {
    static ROOTS: OnceLock<Vec<&'static str>> = OnceLock::new();
    ROOTS.get_or_init(|| {
        let modelled = untwist_eval::builtins::all_root_names();
        let names: BTreeSet<_> = modelled.iter().copied().chain(trusted_globals()).collect();
        untwist_core::budget::outlasting(|| names.into_iter().collect())
    })
}

fn global_keys() -> &'static [&'static str] {
    static KEYS: OnceLock<Vec<&'static str>> = OnceLock::new();
    KEYS.get_or_init(|| {
        let keys = root_names().iter().copied().chain(GLOBAL_KEYS);
        untwist_core::budget::outlasting(|| keys.collect())
    })
}

pub(crate) fn built_ins_unpatched(program: &Program<'_>) -> bool {
    let allocator = Allocator::default();
    let mut view = program.clone_in(&allocator);
    helpers::simplify(&mut view, &allocator);
    let view_scoping = build_scoping(&view).scoping;
    unpatched_in_every_input(&view, &view_scoping, every_builtin())
}

pub(super) fn every_builtin() -> &'static Reliance {
    static MEMBERS: OnceLock<[Members; 1]> = OnceLock::new();
    static RELIANCE: OnceLock<Reliance> = OnceLock::new();
    RELIANCE.get_or_init(|| Reliance {
        roots: root_names(),
        members: MEMBERS.get_or_init(|| [(GLOBAL, false, global_keys())]),
    })
}

struct Keys<'s> {
    scoping: &'s Scoping,
    decoded: FxHashMap<Span, &'s Const>,
    constants: FxHashMap<SymbolId, &'s Const>,
    reads: Vec<(Span, Const)>,
}

impl<'a> Visit<'a> for Keys<'_> {
    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        if it.kind == VariableDeclarationKind::Const {
            for declarator in &it.declarations {
                let (BindingPattern::BindingIdentifier(id), Some(init)) =
                    (&declarator.id, &declarator.init)
                else {
                    continue;
                };
                let Expression::CallExpression(call) = chosen(init, 0) else {
                    continue;
                };
                if let (Some(symbol), Some(value)) =
                    (id.symbol_id.get(), self.decoded.get(&call.span))
                {
                    self.constants.insert(symbol, value);
                }
            }
        }
        walk::walk_variable_declaration(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let value =
            resolved_symbol(it, self.scoping).and_then(|symbol| self.constants.get(&symbol));
        if let Some(value) = value {
            self.reads.push((it.span, (*value).clone()));
        }
    }
}

pub(super) fn constant_reads(
    program: &Program<'_>,
    scoping: &Scoping,
    decoded: &[(Span, Const)],
) -> Vec<(Span, Const)> {
    let mut keys = Keys {
        scoping,
        decoded: decoded.iter().map(|(span, value)| (*span, value)).collect(),
        constants: FxHashMap::default(),
        reads: Vec::new(),
    };
    keys.visit_program(program);
    keys.reads.clear();
    keys.visit_program(program);
    keys.reads
}

pub(super) fn intact_once_decoded(program: &Program<'_>, scoping: &Scoping, plan: &Plan) -> bool {
    if !plan.unwrap {
        return false;
    }
    let keys = constant_reads(program, scoping, &plan.decoded);
    let allocator = Allocator::default();
    let builder = AstBuilder::new(&allocator);
    let mut view = program.clone_in(&allocator);
    let mut view_scoping = build_scoping(&view).scoping;
    let Some(edits) = edits(plan, &keys, &builder) else {
        return false;
    };
    if apply_edits(edits, &mut view, &allocator, &mut view_scoping).is_none() {
        return false;
    }
    if !unwrap(plan, &mut view, &builder) {
        return false;
    }
    helpers::simplify(&mut view, &allocator);
    let view_scoping = build_scoping(&view).scoping;
    unpatched_in_every_input(&view, &view_scoping, every_builtin())
}
