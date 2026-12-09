use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::host_globals::{is_host_global, is_host_global_property};
use untwist_core::pass::Cx;
use untwist_core::semantic::{other_inputs_given, top_level_is_local};

use crate::calls::agnostic::{global_reach, ReachWatch};
use crate::inert_trees::is_inert_tree;

const UNWRITABLE_GLOBALS: [&str; 3] = ["undefined", "NaN", "Infinity"];

const EVAL: &str = "eval";

#[derive(Default)]
struct Found {
    declarations: FxHashMap<SymbolId, Vec<Span>>,
    writes: FxHashMap<SymbolId, Vec<Span>>,
    spans: FxHashMap<Span, usize>,
}

impl Found {
    fn spans_of(&self, symbol: SymbolId) -> impl Iterator<Item = Span> + '_ {
        let declarations = self.declarations.get(&symbol).into_iter().flatten();
        let writes = self.writes.get(&symbol).into_iter().flatten();
        declarations.chain(writes).copied()
    }

    fn removable(&self, symbol: SymbolId) -> bool {
        self.spans_of(symbol)
            .all(|span| span.start < span.end && self.spans.get(&span) == Some(&1))
    }
}

struct Scan<'s> {
    scoping: &'s Scoping,
    wanted: FxHashSet<SymbolId>,
    found: Found,
    dynamic_scope: bool,
}

fn declared(statement: &Statement<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    if declaration.kind != VariableDeclarationKind::Var || declaration.declare {
        return None;
    }
    let [declarator] = declaration.declarations.as_slice() else {
        return None;
    };
    let BindingPattern::BindingIdentifier(id) = &declarator.id else {
        return None;
    };
    let inert = declarator
        .init
        .as_ref()
        .is_none_or(|init| is_inert_tree(init, scoping));
    inert.then(|| id.symbol_id.get()).flatten()
}

fn written(statement: &Statement<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::AssignmentExpression(assignment) = statement.expression.without_parentheses()
    else {
        return None;
    };
    let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
        return None;
    };
    if assignment.operator != AssignmentOperator::Assign
        || !is_inert_tree(&assignment.right, scoping)
    {
        return None;
    }
    scoping
        .get_reference(target.reference_id.get()?)
        .symbol_id()
}

struct Counts {
    spans: FxHashMap<Span, usize>,
}

impl<'a> VisitJs<'a> for Counts {
    fn visit_statements(&mut self, it: &AVec<'a, Statement<'a>>) {
        for statement in it {
            if let Some(count) = self.spans.get_mut(&statement.span()) {
                *count += 1;
            }
        }
        walk_js::walk_statements(self, it);
    }
}

fn count_spans(program: &Program<'_>, found: &mut Found) {
    let spans: FxHashMap<Span, usize> = found
        .declarations
        .values()
        .chain(found.writes.values())
        .flatten()
        .map(|span| (*span, 0))
        .collect();
    if spans.is_empty() {
        return;
    }
    let mut counts = Counts { spans };
    counts.visit_program(program);
    found.spans = counts.spans;
}

impl<'a> VisitJs<'a> for Scan<'_> {
    fn visit_statements(&mut self, it: &AVec<'a, Statement<'a>>) {
        for statement in it {
            let declared = declared(statement, self.scoping).filter(|s| self.wanted.contains(s));
            if let Some(symbol) = declared {
                let spans = self.found.declarations.entry(symbol).or_default();
                spans.push(statement.span());
            } else if let Some(symbol) = written(statement, self.scoping) {
                if self.wanted.contains(&symbol) {
                    let spans = self.found.writes.entry(symbol).or_default();
                    spans.push(statement.span());
                }
            }
        }
        walk_js::walk_statements(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if matches!(it.callee.without_parentheses(), Expression::Identifier(id) if id.name == EVAL)
        {
            self.dynamic_scope = true;
        }
        walk_js::walk_call_expression(self, it);
    }

    fn visit_with_statement(&mut self, it: &WithStatement<'a>) {
        self.dynamic_scope = true;
        walk_js::walk_with_statement(self, it);
    }
}

fn catch_names(scoping: &Scoping) -> FxHashSet<&str> {
    scoping
        .symbol_ids()
        .filter(|symbol| scoping.symbol_flags(*symbol).is_catch_variable())
        .map(|symbol| scoping.symbol_name(symbol))
        .collect()
}

fn only_written(scoping: &Scoping, symbol: SymbolId) -> bool {
    let flags = scoping.symbol_flags(symbol);
    let only_var = flags & !SymbolFlags::FunctionScopedVariable == SymbolFlags::empty();
    only_var
        && scoping.symbol_redeclarations(symbol).is_empty()
        && !scoping.get_resolved_reference_ids(symbol).is_empty()
        && scoping
            .get_resolved_references(symbol)
            .all(|reference| reference.is_write() && !reference.is_read())
}

fn write_only(scoping: &Scoping, symbol: SymbolId, writes: usize) -> bool {
    only_written(scoping, symbol) && scoping.get_resolved_reference_ids(symbol).len() == writes
}

fn all_only_written(scoping: &Scoping) -> FxHashSet<SymbolId> {
    scoping
        .symbol_ids()
        .filter(|symbol| only_written(scoping, *symbol))
        .collect()
}

struct Lane {
    globals: bool,
    unsafe_lane: bool,
}

impl Lane {
    fn of(program: &Program<'_>, cx: &Cx<'_, '_>) -> Self {
        Self {
            globals: !cx.opts.nested_root && !top_level_is_local(program),
            unsafe_lane: cx.opts.unsafe_transforms,
        }
    }

    fn may_drop_global(&self, name: &str) -> bool {
        self.unsafe_lane
            && !other_inputs_given()
            && !UNWRITABLE_GLOBALS.contains(&name)
            && !is_host_global(name)
            && !is_host_global_property(name)
    }
}

fn candidates(found: &Found, scoping: &Scoping, lane: &Lane) -> (Vec<SymbolId>, Vec<SymbolId>) {
    let catches = catch_names(scoping);
    let root = scoping.root_scope_id();
    let mut nested = Vec::new();
    let mut globals = Vec::new();
    for (symbol, declarations) in &found.declarations {
        let writes = found.writes.get(symbol).map_or(0, Vec::len);
        let name = scoping.symbol_name(*symbol);
        let single = declarations.len() == 1 && writes > 0;
        if !single || catches.contains(name) || !found.removable(*symbol) {
            continue;
        }
        if !write_only(scoping, *symbol, writes) {
            continue;
        }
        let global = lane.globals && scoping.symbol_scope_id(*symbol) == root;
        match global {
            false => nested.push(*symbol),
            true if lane.may_drop_global(name) => globals.push(*symbol),
            true => {}
        }
    }
    (nested, globals)
}

fn unreached(program: &Program<'_>, scoping: &Scoping, globals: Vec<SymbolId>) -> Vec<SymbolId> {
    if globals.is_empty() {
        return globals;
    }
    let names: Vec<&str> = globals
        .iter()
        .map(|symbol| scoping.symbol_name(*symbol))
        .collect();
    let watch = ReachWatch {
        names: &names,
        props: &names,
        fns: &[],
        observe: true,
    };
    let found = global_reach(program, scoping, (None, &[]), watch);
    if found.reach.is_some() || found.reach_by_code.is_some() || found.observed.is_some() {
        return Vec::new();
    }
    globals
}

pub(crate) fn removals(program: &Program<'_>, cx: &Cx<'_, '_>) -> Vec<Span> {
    let scoping = cx.scoping();
    let wanted = all_only_written(scoping);
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut scan = Scan {
        scoping,
        wanted,
        found: Found::default(),
        dynamic_scope: false,
    };
    scan.visit_program(program);
    if scan.dynamic_scope {
        return Vec::new();
    }
    let mut found = scan.found;
    count_spans(program, &mut found);
    let lane = Lane::of(program, cx);
    let (mut symbols, globals) = candidates(&found, scoping, &lane);
    symbols.extend(unreached(program, scoping, globals));
    let mut spans = Vec::new();
    for symbol in symbols {
        spans.extend(found.spans_of(symbol));
    }
    spans.sort_unstable();
    spans
}
