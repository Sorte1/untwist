use std::sync::OnceLock;

use oxc_allocator::{Allocator, CloneIn};
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{walk, walk_mut, Visit, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::semantic::build_scoping;
use untwist_core::semantic::builtins::{unpatched_in_every_input, Members, Reliance};
use untwist_eval::fold::{const_to_expression, Const};

use super::envelope::chosen;
use super::helpers;
use super::plan::Plan;
use super::rewrite::{apply_edits, edits, unwrap};
use crate::afterpack_opaque::known_reads;
use crate::bindings::resolved_symbol;
use crate::callable::trusted_globals;
use crate::iterable_spreads::{self, spreads_a_copy_chain};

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
        let trusted = trusted_globals().filter(|name| !modelled.contains(name));
        untwist_core::budget::outlasting(|| modelled.iter().copied().chain(trusted).collect())
    })
}

fn global_keys() -> &'static [&'static str] {
    static KEYS: OnceLock<Vec<&'static str>> = OnceLock::new();
    KEYS.get_or_init(|| {
        let keys = root_names().iter().copied().chain(GLOBAL_KEYS);
        untwist_core::budget::outlasting(|| keys.collect())
    })
}

struct Pin<'k, 'a> {
    known: &'k FxHashMap<Span, Const>,
    builder: AstBuilder<'a>,
}

impl<'a> VisitMut<'a> for Pin<'_, 'a> {
    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        let value = match it {
            Expression::Identifier(id) => self.known.get(&id.span),
            _ => None,
        };
        match value.and_then(|value| const_to_expression(value, it.span(), &self.builder)) {
            Some(literal) => *it = literal,
            None => walk_mut::walk_expression(self, it),
        }
    }
}

pub(super) fn simplify<'a>(
    view: &mut Program<'a>,
    allocator: &'a Allocator,
    known: &FxHashMap<Span, Const>,
) {
    if !known.is_empty() {
        Pin {
            known,
            builder: AstBuilder::new(allocator),
        }
        .visit_program(view);
    }
    helpers::simplify(view, allocator);
}

fn simplified<'a>(
    program: &Program<'_>,
    scoping: &Scoping,
    allocator: &'a Allocator,
) -> Program<'a> {
    let mut view = program.clone_in(allocator);
    simplify(&mut view, allocator, &known_reads(program, scoping));
    view
}

pub(crate) fn built_ins_unpatched(program: &Program<'_>, scoping: &Scoping) -> bool {
    let allocator = Allocator::default();
    let view = simplified(program, scoping, &allocator);
    let view_scoping = build_scoping(&view).scoping;
    unpatched_in_every_input(&view, &view_scoping, every_builtin())
}

pub(crate) fn iterable_spreads(
    program: &Program<'_>,
    scoping: &Scoping,
) -> Option<FxHashSet<Span>> {
    if !spreads_a_copy_chain(program) {
        return None;
    }
    let allocator = Allocator::default();
    let view = simplified(program, scoping, &allocator);
    let view_scoping = build_scoping(&view).scoping;
    unpatched_in_every_input(&view, &view_scoping, every_builtin())
        .then(|| iterable_spreads::iterable_spreads(&view, &view_scoping))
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
    simplify(&mut view, &allocator, &known_reads(program, scoping));
    let view_scoping = build_scoping(&view).scoping;
    unpatched_in_every_input(&view, &view_scoping, every_builtin())
}
