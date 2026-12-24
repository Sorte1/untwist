use oxc_allocator::{Allocator, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::VisitJs;
use oxc_semantic::Scoping;
use oxc_span::{Span, SPAN};
use oxc_syntax::number::NumberBase;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::readonly::{scan_symbol_uses, ObjectUses};
use untwist_core::ast_util::use_markers;
use untwist_core::semantic::{is_constant_binding, scope_hazard};

use super::called::search_aliases_and_values;
use super::spans::Edits;
use super::{Declared, Search};
use crate::branch_reach::in_branches;

fn marker<'a>(alloc: &'a Allocator, name: &'a str) -> Expression<'a> {
    let builder = AstBuilder::new(alloc);
    let number = f64::from(use_markers::place());
    let argument =
        Expression::new_numeric_literal(SPAN, number, None, NumberBase::Decimal, &builder);
    let mut arguments = AVec::new_in(&builder);
    arguments.push(Argument::from(argument));
    let callee = Expression::new_identifier(SPAN, name, &builder);
    Expression::new_call_expression(SPAN, callee, None, arguments, false, &builder)
}

fn own_reads(declared: &Declared, uses: &ObjectUses) -> usize {
    uses.reads
        .iter()
        .filter(|read| super::value_span(declared, &read.name).is_some())
        .count()
}

fn uncertain<'u>(
    declared: &'u Declared,
    uses: &'u ObjectUses,
    harmless: &'u FxHashSet<Span>,
) -> impl Iterator<Item = Span> + 'u {
    let foreign = uses
        .reads
        .iter()
        .filter(|read| super::value_span(declared, &read.name).is_none())
        .map(|read| read.object_span);
    let opaque = uses.opaque_spans.iter().copied();
    opaque
        .filter(|span| !harmless.contains(span))
        .chain(foreign)
}

struct Group<'d> {
    declared: &'d Declared,
    members: Vec<SymbolId>,
}

fn uses_to_mark(
    group: &Group<'_>,
    uses: &FxHashMap<SymbolId, ObjectUses>,
    harmless: &FxHashSet<Span>,
) -> Option<Vec<Span>> {
    let members: Vec<&ObjectUses> = group
        .members
        .iter()
        .filter_map(|symbol| uses.get(symbol))
        .collect();
    let is_read = members
        .iter()
        .any(|uses| own_reads(group.declared, uses) > 0);
    if !is_read || members.iter().any(|uses| uses.writes > 0) {
        return None;
    }
    Some(
        members
            .iter()
            .flat_map(|uses| uncertain(group.declared, uses, harmless))
            .collect(),
    )
}

fn constant_objects(program: &Program<'_>, scoping: &Scoping) -> Vec<Declared> {
    let mut search = Search::default();
    search.visit_program(program);
    search.found.retain(|declared| {
        scoping.symbol_scope_id(declared.symbol) != scoping.root_scope_id()
            && is_constant_binding(scoping, declared.symbol)
    });
    search.found
}

fn planned_uses(program: &Program<'_>, scoping: &Scoping) -> FxHashSet<Span> {
    let objects = constant_objects(program, scoping);
    let symbols: FxHashSet<SymbolId> = objects.iter().map(|object| object.symbol).collect();
    if symbols.is_empty() {
        return FxHashSet::default();
    }
    let search = search_aliases_and_values(program, scoping, &symbols);
    let mut harmless = search.callees;
    harmless.extend(search.aliases.iter().map(|alias| alias.read));
    let mut members: FxHashMap<SymbolId, Vec<SymbolId>> = FxHashMap::default();
    for alias in &search.aliases {
        members.entry(alias.object).or_default().push(alias.symbol);
    }
    let known: FxHashSet<SymbolId> = symbols
        .iter()
        .copied()
        .chain(search.aliases.iter().map(|alias| alias.symbol))
        .collect();
    let uses = scan_symbol_uses(program, scoping, &known).uses;
    let groups: Vec<Vec<Span>> = objects
        .iter()
        .map(|declared| {
            let mut members = members.remove(&declared.symbol).unwrap_or_default();
            members.push(declared.symbol);
            Group { declared, members }
        })
        .filter_map(|group| uses_to_mark(&group, &uses, &harmless))
        .filter(|spans| !spans.is_empty())
        .collect();
    markable(program, scoping, groups, &search.values)
}

fn markable(
    program: &Program<'_>,
    scoping: &Scoping,
    groups: Vec<Vec<Span>>,
    values: &FxHashSet<Span>,
) -> FxHashSet<Span> {
    let spans: FxHashSet<Span> = groups.iter().flatten().copied().collect();
    if spans.is_empty() {
        return spans;
    }
    let branched = in_branches(program, scoping, &spans);
    groups
        .into_iter()
        .filter(|spans| {
            spans
                .iter()
                .all(|span| *span != SPAN && branched.contains(span) && values.contains(span))
        })
        .flatten()
        .collect()
}

fn is_taken(program: &Program<'_>, scoping: &Scoping, name: &str) -> bool {
    let is_bound = scoping
        .symbol_ids()
        .any(|symbol| scoping.symbol_name(symbol) == name);
    let is_first = !use_markers::outstanding();
    let is_named = program.source_text.contains(name)
        || scoping.root_unresolved_references().contains_key(name);
    is_bound || (is_first && is_named)
}

pub(crate) fn mark_uncertain_uses<'a>(
    alloc: &'a Allocator,
    program: &mut Program<'a>,
    scoping: &Scoping,
) -> bool {
    let Some(name) = use_markers::allowed_name() else {
        return false;
    };
    if scope_hazard(scoping).is_some() || is_taken(program, scoping, &name) {
        return false;
    }
    let uses = planned_uses(program, scoping);
    if uses.is_empty() {
        return false;
    }
    let name = alloc.alloc_str(&name);
    let mut edits = Edits::default();
    let inserted = uses
        .iter()
        .filter(|span| edits.insert(**span, marker(alloc, name)))
        .count();
    let placed = edits.apply(program, alloc);
    if inserted != uses.len() || placed != uses.len() {
        use_markers::fail();
    }
    placed > 0
}
