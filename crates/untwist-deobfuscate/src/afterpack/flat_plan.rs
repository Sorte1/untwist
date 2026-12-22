use oxc_allocator::{Allocator, CloneIn, GetAllocator};
use oxc_ast::ast::*;
use oxc_ast::builder::{AstBuilder, GetAstBuilder};
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::ast_util::edit::ExprEdits;
use untwist_core::pass::Cx;
use untwist_core::semantic::build_scoping;
use untwist_core::semantic::builtins::unpatched_in_every_input;
use untwist_eval::fold::{const_to_expression, Const};

use super::flat::{mentions, parts, spans_within, value_spans, Flat};
use super::plan::{call_text, literal_call, unprinted};
use super::rewrite::apply_edits;
use super::sandbox::Sandbox;
use super::view::{constant_reads, every_builtin, simplify};
use crate::afterpack_module::Late;
use crate::afterpack_opaque::known_reads;
use crate::bindings::resolved_symbol;
use crate::hooked::Hooks;

pub(super) struct FlatPlan {
    pub(super) decoded: Vec<(Span, Const)>,
    pub(super) removed: FxHashSet<Span>,
    pub(super) every_decoder: bool,
}

struct Sites<'s, 'x> {
    scoping: &'s Scoping,
    sandbox: &'s mut Sandbox<'x>,
    decoders: &'s FxHashSet<SymbolId>,
    late: &'s Late,
    ready: usize,
    found: Vec<(Span, Const, SymbolId)>,
}

impl Sites<'_, '_> {
    fn call(&mut self, it: &CallExpression<'_>) {
        let Expression::Identifier(callee) = &it.callee else {
            return;
        };
        let symbol = resolved_symbol(callee, self.scoping).filter(|s| self.decoders.contains(s));
        let Some(symbol) = symbol else {
            return;
        };
        if literal_call(it) && self.late.after(it.span, self.ready) {
            let name = callee.name.as_str();
            let key = call_text(name, it);
            if let Some(value) = self.sandbox.decode(name, it, &key) {
                self.found.push((it.span, value, symbol));
            }
        }
    }

    fn scan(&mut self, program: &Program<'_>) {
        let mut expression = |it: &Expression<'_>| {
            if let Expression::CallExpression(call) = it {
                self.call(call);
            }
        };
        Hooks {
            expression: Some(&mut expression),
            ..Hooks::default()
        }
        .visit_program(program);
    }
}

fn removed(
    program: &Program<'_>,
    flat: &Flat<'_, '_>,
    scoping: &Scoping,
    decoded_count: impl Fn(SymbolId) -> usize,
) -> (FxHashSet<Span>, bool) {
    let gone: Vec<_> = flat
        .decoders
        .iter()
        .filter(|b| decoded_count(b.symbol) == scoping.get_resolved_reference_ids(b.symbol).len())
        .copied()
        .collect();
    let regions = value_spans(&gone);
    let texts: FxHashSet<SymbolId> = flat.texts.iter().map(|b| b.symbol).collect();
    let found = mentions(scoping, &texts, |hooks| hooks.visit_program(program));
    let quiet_texts = flat.texts.iter().filter(|b| {
        found
            .get(&b.symbol)
            .is_none_or(|spans| spans_within(spans, &regions))
    });
    let spans = gone
        .iter()
        .chain(quiet_texts)
        .map(|binding| binding.declarator)
        .chain(flat.idle.iter().copied())
        .collect();
    (spans, gone.len() == flat.decoders.len())
}

pub(super) fn plan(
    program: &Program<'_>,
    flat: &Flat<'_, '_>,
    scoping: &Scoping,
    unsafe_lane: bool,
    late: &Late,
) -> Option<FlatPlan> {
    let allocator = Allocator::default();
    let mut sandbox = Sandbox::build(&parts(flat, scoping), true, &allocator)?;
    let decoders: FxHashSet<SymbolId> = flat.decoders.iter().map(|b| b.symbol).collect();
    let mut sites = Sites {
        scoping,
        sandbox: &mut sandbox,
        decoders: &decoders,
        late,
        ready: flat.ready,
        found: Vec::new(),
    };
    sites.scan(program);
    let (decoded, counted) = unprinted(program, scoping, sites.found, unsafe_lane);
    if decoded.is_empty() {
        return None;
    }
    let (removed, every_decoder) = removed(program, flat, scoping, |symbol| {
        counted.get(&symbol).copied().unwrap_or(0)
    });
    Some(FlatPlan {
        decoded,
        removed,
        every_decoder,
    })
}

fn edits<'a>(decoded: &[(Span, Const)], builder: &impl GetAstBuilder<'a>) -> Option<ExprEdits<'a>> {
    let mut edits = ExprEdits::new();
    for (span, value) in decoded {
        if !edits.insert(*span, const_to_expression(value, *span, builder)?) {
            return None;
        }
    }
    Some(edits)
}

fn remove_declarators(program: &mut Program<'_>, removed: &FxHashSet<Span>) -> usize {
    let mut changes = 0;
    for statement in program.body.iter_mut() {
        if let Statement::VariableDeclaration(declaration) = statement {
            let before = declaration.declarations.len();
            declaration
                .declarations
                .retain(|declarator| !removed.contains(&declarator.span));
            changes += before - declaration.declarations.len();
        }
    }
    program.body.retain(|statement| {
        !matches!(statement, Statement::VariableDeclaration(declaration)
            if declaration.declarations.is_empty())
    });
    changes
}

pub(super) fn intact_once_decoded(
    program: &Program<'_>,
    scoping: &Scoping,
    plan: &FlatPlan,
) -> bool {
    if !plan.every_decoder {
        return false;
    }
    let mut decoded = plan.decoded.clone();
    decoded.extend(constant_reads(program, scoping, &plan.decoded));
    let allocator = Allocator::default();
    let builder = AstBuilder::new(&allocator);
    let mut view = program.clone_in(&allocator);
    let mut view_scoping = build_scoping(&view).scoping;
    let Some(edits) = edits(&decoded, &builder) else {
        return false;
    };
    if apply_edits(edits, &mut view, &allocator, &mut view_scoping).is_none() {
        return false;
    }
    remove_declarators(&mut view, &plan.removed);
    simplify(&mut view, &allocator, &known_reads(program, scoping));
    let view_scoping = build_scoping(&view).scoping;
    unpatched_in_every_input(&view, &view_scoping, every_builtin())
}

pub(super) fn rewrite<'a>(
    program: &mut Program<'a>,
    cx: &mut Cx<'a, '_>,
    plan: &FlatPlan,
) -> usize {
    let Some(edits) = edits(&plan.decoded, &*cx) else {
        return 0;
    };
    let wanted = edits.len();
    let allocator = cx.allocator();
    let applied = edits.apply(program, allocator, cx.scoping_mut());
    if applied != wanted {
        return applied;
    }
    applied + remove_declarators(program, &plan.removed)
}
