use std::borrow::Cow;

use oxc_allocator::{GetAllocator, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::ast_util::edit::StmtEdits;
use untwist_core::ast_util::readonly::UsesScan;
use untwist_core::pass::Cx;
use untwist_core::semantic::is_constant_binding;

use crate::notes;

use super::aliases::opaque_scope;
use super::assembled::{assembled_by, resolved, Assembled};
use super::dead::{dead_branch_parts, predicate_branches, DeadPart};
use super::nested_proof::annex_b_written;
use super::{cff_value, is_dispatch_object, single_declarator, CffProps, PASS};

struct ReboundObject<'p> {
    alias: SymbolId,
    assembled: Assembled<'p>,
    props: CffProps<'p, 'p>,
}

fn is_nested(scoping: &Scoping, symbol: SymbolId) -> bool {
    scoping.symbol_scope_id(symbol) != scoping.root_scope_id()
}

fn is_rebound_local(scoping: &Scoping, symbol: SymbolId) -> bool {
    scoping.symbol_is_mutated(symbol)
        && scoping.symbol_redeclarations(symbol).is_empty()
        && is_nested(scoping, symbol)
}

fn is_constant_local(scoping: &Scoping, symbol: SymbolId) -> bool {
    is_constant_binding(scoping, symbol) && is_nested(scoping, symbol)
}

fn sole_declarator<'p>(stmt: &'p Statement<'p>) -> Option<(SymbolId, &'p Expression<'p>)> {
    let (id, init) = single_declarator(stmt)?;
    Some((id.symbol_id.get()?, init?))
}

fn props_of<'p>(assembled: &Assembled<'p>) -> Option<CffProps<'p, 'p>> {
    let literal = assembled.object().properties.iter().map(|property| {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return None;
        };
        let name = untwist_core::ast_util::prop::prop_name(&property.key)?;
        Some((name, cff_value(&property.value)?))
    });
    let added = assembled
        .added()
        .iter()
        .map(|(name, value)| Some((Cow::Borrowed(*name), cff_value(value)?)));
    literal.chain(added).collect()
}

fn has_repeated_key(props: &CffProps<'_, '_>) -> bool {
    let mut seen = FxHashSet::default();
    props.iter().any(|(key, _)| !seen.insert(key.as_ref()))
}

fn rebound_object<'p>(
    statements: &'p [Statement<'p>],
    scoping: &Scoping,
) -> Option<ReboundObject<'p>> {
    let (alias, assembled) = assembled_by(statements, scoping, sole_declarator)?;
    if !is_rebound_local(scoping, assembled.base()) || !is_constant_local(scoping, alias) {
        return None;
    }
    let props = props_of(&assembled)?;
    let known = !props.is_empty() && !has_repeated_key(&props) && is_dispatch_object(&props);
    known.then_some(ReboundObject {
        alias,
        assembled,
        props,
    })
}

pub(super) fn is_rebound_object<'p>(statements: &'p [Statement<'p>], scoping: &Scoping) -> bool {
    rebound_object(statements, scoping).is_some()
}

struct Search<'s, 'p> {
    scoping: &'s Scoping,
    found: Vec<ReboundObject<'p>>,
}

impl<'p> VisitJs<'p> for Search<'_, 'p> {
    fn visit_statements(&mut self, it: &AVec<'p, Statement<'p>>) {
        let it: &'p AVec<'p, Statement<'p>> = self.alloc(it);
        let scoping = self.scoping;
        self.found
            .extend((0..it.len()).filter_map(|start| rebound_object(&it[start..], scoping)));
        walk_js::walk_statements(self, it);
    }
}

struct LiveUses<'k> {
    dead: &'k FxHashSet<usize>,
    uses: UsesScan<'k>,
}

impl<'a> VisitJs<'a> for LiveUses<'_> {
    fn visit_statement(&mut self, it: &Statement<'a>) {
        if !self.dead.contains(&(std::ptr::from_ref(it) as usize)) {
            walk_js::walk_statement(self, it);
        }
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        let live = !self.dead.contains(&(std::ptr::from_ref(it) as usize));
        if live && self.uses.descends_into(it) {
            walk_js::walk_expression(self, it);
        }
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.uses.reference(it);
    }
}

fn alias_only_reads_its_keys(
    program: &Program<'_>,
    object: &ReboundObject<'_>,
    dead: &FxHashSet<usize>,
    scoping: &Scoping,
) -> bool {
    let symbols = FxHashSet::from_iter([object.alias]);
    let mut live = LiveUses {
        dead,
        uses: UsesScan::new(scoping, &symbols),
    };
    live.visit_program(program);
    live.uses.finish().of(object.alias).is_some_and(|uses| {
        uses.writes == 0
            && uses.opaque == 0
            && uses
                .reads
                .iter()
                .all(|read| object.props.iter().any(|(key, _)| *key == read.name))
    })
}

struct DeadRebinds<'k> {
    scoping: &'k Scoping,
    assembled: &'k Assembled<'k>,
    dead: &'k FxHashSet<usize>,
    depth: usize,
    listed: bool,
    statement: Option<Span>,
    found: Vec<Span>,
    unproven: bool,
}

impl DeadRebinds<'_> {
    fn within(&mut self, node: usize, walk: impl FnOnce(&mut Self)) {
        let entered = usize::from(self.dead.contains(&node));
        self.depth += entered;
        walk(self);
        self.depth -= entered;
    }
}

impl<'a> untwist_core::visit_js::VisitJs<'a> for DeadRebinds<'_> {
    untwist_core::hooks!(
        visit_statement,
        visit_statements,
        visit_expression,
        visit_identifier_reference
    );

    fn visit_statements(&mut self, it: &AVec<'a, Statement<'a>>) {
        for stmt in it {
            self.listed = true;
            self.visit_statement(stmt);
        }
    }

    fn visit_statement(&mut self, it: &Statement<'a>) {
        if self.unproven {
            return;
        }
        let outer = self.statement;
        let listed = std::mem::take(&mut self.listed);
        self.within(std::ptr::from_ref(it) as usize, |scan| {
            let removable =
                listed && scan.depth > 0 && matches!(it, Statement::ExpressionStatement(_));
            if removable && scan.statement.is_none() {
                scan.statement = Some(it.span());
            }
            untwist_core::visit_js::walk_js::walk_statement(scan, it);
        });
        self.statement = outer;
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if self.unproven {
            return;
        }
        self.within(std::ptr::from_ref(it) as usize, |scan| {
            untwist_core::visit_js::walk_js::walk_expression(scan, it);
        });
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if resolved(it, self.scoping) != Some(self.assembled.base()) || self.assembled.builds(it) {
            return;
        }
        match self.statement.filter(|span| !span.is_empty()) {
            Some(span) => self.found.push(span),
            None => self.unproven = true,
        }
    }
}

fn dead_rebinds(
    program: &Program<'_>,
    object: &ReboundObject<'_>,
    dead: &FxHashSet<usize>,
    scoping: &Scoping,
) -> Vec<Span> {
    if dead.is_empty() || !alias_only_reads_its_keys(program, object, dead, scoping) {
        return Vec::new();
    }
    let mut scan = DeadRebinds {
        scoping,
        assembled: &object.assembled,
        dead,
        depth: 0,
        listed: false,
        statement: None,
        found: Vec::new(),
        unproven: false,
    };
    untwist_core::visit_js::VisitJs::visit_program(&mut scan, program);
    match scan.unproven {
        true => Vec::new(),
        false => scan.found,
    }
}

fn planned<'p>(program: &'p Program<'p>, cx: &Cx<'_, '_>) -> FxHashSet<Span> {
    let scoping = cx.scoping();
    let mut search = Search {
        scoping,
        found: Vec::new(),
    };
    search.visit_program(program);
    if search.found.is_empty() || opaque_scope(scoping) {
        return FxHashSet::default();
    }
    if let Some(writes) = annex_b_written(program, scoping) {
        search.found.retain(|object| {
            !writes.may_write(object.assembled.base()) && !writes.may_write(object.alias)
        });
    }
    if search.found.is_empty() {
        return FxHashSet::default();
    }
    let branches = predicate_branches(program, scoping);
    search
        .found
        .iter()
        .flat_map(|object| {
            let dead = dead_branch_parts(&branches, object.alias, &object.props, cx)
                .iter()
                .map(DeadPart::node)
                .collect();
            dead_rebinds(program, object, &dead, scoping)
        })
        .collect()
}

pub(super) fn remove_dead_rebinds<'a>(program: &mut Program<'a>, cx: &mut Cx<'a, '_>) -> usize {
    if !cx.opts.extended {
        return 0;
    }
    let mut removals = StmtEdits::new();
    for span in planned(program, cx) {
        removals.remove(span);
    }
    let wanted = removals.len();
    if wanted == 0 {
        return 0;
    }
    let applied = removals.apply(program, cx.allocator(), cx.scoping_mut());
    if applied != wanted {
        cx.note(
            notes::planned_and_applied_edits(PASS, wanted, applied),
            None,
        );
    }
    applied
}
