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
use super::writes::{outermost, Write, Writes};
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

#[derive(Default)]
struct Marked {
    uses: Vec<Span>,
    writes: Vec<Write>,
}

impl Marked {
    fn is_empty(&self) -> bool {
        self.uses.is_empty() && self.writes.is_empty()
    }

    fn held_ids(&self) -> impl Iterator<Item = Span> + '_ {
        let written = self.writes.iter().map(|write| write.id);
        self.uses.iter().copied().chain(written)
    }

    fn replaced(&self) -> impl Iterator<Item = Span> + '_ {
        let written = self.writes.iter().map(|write| write.whole);
        self.uses.iter().copied().chain(written)
    }
}

fn uses_to_mark(
    group: &Group<'_>,
    uses: &FxHashMap<SymbolId, ObjectUses>,
    harmless: &FxHashSet<Span>,
    writes: &Writes<'_>,
) -> Option<Marked> {
    let members: Vec<(SymbolId, &ObjectUses)> = group
        .members
        .iter()
        .filter_map(|symbol| Some((*symbol, uses.get(symbol)?)))
        .collect();
    let is_read = members
        .iter()
        .any(|(_, uses)| own_reads(group.declared, uses) > 0);
    if !is_read {
        return None;
    }
    let writes: Vec<Write> = members
        .iter()
        .map(|(symbol, uses)| writes.covering(*symbol, uses))
        .collect::<Option<Vec<_>>>()?
        .concat();
    let uses = members
        .iter()
        .flat_map(|(_, uses)| uncertain(group.declared, uses, harmless))
        .filter(|span| !writes.iter().any(|write| write.holds(*span)))
        .collect();
    Some(Marked { uses, writes })
}

fn settled_objects(program: &Program<'_>, scoping: &Scoping, writes: &Writes<'_>) -> Vec<Declared> {
    let mut search = Search::default();
    search.visit_program(program);
    search.found.retain(|declared| {
        scoping.symbol_scope_id(declared.symbol) != scoping.root_scope_id()
            && (is_constant_binding(scoping, declared.symbol)
                || writes.cover_every_rebinding(declared.symbol))
    });
    search.found
}

#[derive(Default)]
struct Plan {
    spans: FxHashSet<Span>,
    holds_a_write: bool,
}

fn planned_uses(program: &Program<'_>, scoping: &Scoping) -> Plan {
    let writes = match use_markers::allows_writes() {
        true => Writes::of(program, scoping),
        false => Writes::none(scoping),
    };
    let objects = settled_objects(program, scoping, &writes);
    let symbols: FxHashSet<SymbolId> = objects.iter().map(|object| object.symbol).collect();
    if symbols.is_empty() {
        return Plan::default();
    }
    let search = search_aliases_and_values(program, scoping, &symbols, &writes);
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
    let groups: Vec<Marked> = objects
        .iter()
        .map(|declared| {
            let mut members = members.remove(&declared.symbol).unwrap_or_default();
            members.push(declared.symbol);
            Group { declared, members }
        })
        .filter_map(|group| uses_to_mark(&group, &uses, &harmless, &writes))
        .filter(|marked| !marked.is_empty())
        .collect();
    markable(program, scoping, groups, &search.values)
}

fn markable(
    program: &Program<'_>,
    scoping: &Scoping,
    groups: Vec<Marked>,
    values: &FxHashSet<Span>,
) -> Plan {
    let spans: FxHashSet<Span> = groups.iter().flat_map(Marked::held_ids).collect();
    if spans.is_empty() {
        return Plan::default();
    }
    let branched = in_branches(program, scoping, &spans);
    let kept: Vec<Marked> = groups
        .into_iter()
        .filter(|marked| {
            marked.uses.iter().all(|span| values.contains(span))
                && marked.held_ids().all(|span| branched.contains(&span))
                && marked.replaced().all(|span| span != SPAN)
        })
        .collect();
    Plan {
        holds_a_write: kept.iter().any(|marked| !marked.writes.is_empty()),
        spans: outermost(kept.iter().flat_map(Marked::replaced).collect()),
    }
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
    let plan = planned_uses(program, scoping);
    let uses = plan.spans;
    if uses.is_empty() {
        return false;
    }
    if plan.holds_a_write {
        use_markers::write_placed();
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
