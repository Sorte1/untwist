use std::borrow::Cow;
use std::cell::OnceCell;

use oxc_allocator::{CloneIn, GetAllocator, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::edit::{ExprEdits, StmtEdits};
use untwist_core::ast_util::prop::prop_name;
use untwist_core::ast_util::readonly::{scan_symbol_uses, ObjectUses, PropRead};
use untwist_core::ast_util::search::expressions_at;
use untwist_core::pass::{Cx, NoteKind, RepeatedSites};
use untwist_core::semantic::{is_bound_outside, is_constant_binding};

use crate::branch_reach::in_branches;
use crate::init_order::{
    reads_are_initialised, refuse_read_before_declaration, scan_init_order, InitOrder,
};
use crate::legacy_reach::{
    allows_keyed_guesses, await_a_last_resort, defer_escapes, note_keyed_guess, note_last_guess,
    speculates_escapes,
};
use crate::notes;
use crate::proof::refuse_annex_b_bindings;

use super::dead::{
    dead_branch_parts, dead_write_statements, mutations_only_in_dead_parts, predicate_branches,
    Branches,
};
use super::guarded::controller_outlives_decoding;
use super::inherited::{count_handed_out_objects, OwnKeys};
use super::nested::{insert_nested, PlannedEdit, Recipe};
use super::reach::refuse_dynamic_reach;
use super::{
    call_site_is_safe, emit_logical_refusals, forwarder_declaration, forwarder_props, inline_site,
    nested_past_the_limit, CffValue, Refusal, SiteSafety, PASS,
};

pub struct DeclaredObject {
    pub statement: Span,
    pub symbol: SymbolId,
    pub object: Span,
}

struct DeclaredSearch {
    extended: bool,
    functions: usize,
    found: Vec<DeclaredObject>,
}

impl<'a> VisitJs<'a> for DeclaredSearch {
    fn visit_statement(&mut self, it: &Statement<'a>) {
        if let Some(found) = declared_object(it, self.extended, self.functions > 0) {
            self.found.push(found);
        }
        walk_js::walk_statement(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        self.functions += 1;
        walk_js::walk_function(self, it, flags);
        self.functions -= 1;
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.functions += 1;
        walk_js::walk_arrow_function_expression(self, it);
        self.functions -= 1;
    }
}

fn declared_object(
    stmt: &Statement<'_>,
    extended: bool,
    in_function: bool,
) -> Option<DeclaredObject> {
    let declared = forwarder_declaration(stmt, extended)?;
    let lone = match declared.keys.as_slice() {
        [key] => !in_function && !super::is_cff_key(key),
        _ => false,
    };
    if declared.keys.is_empty() || lone {
        return None;
    }
    Some(DeclaredObject {
        statement: stmt.span(),
        symbol: declared.symbol,
        object: declared.object,
    })
}

fn collect_candidates(program: &Program<'_>, extended: bool) -> Vec<DeclaredObject> {
    let mut search = DeclaredSearch {
        extended,
        functions: 0,
        found: Vec::new(),
    };
    search.visit_program(program);
    search.found
}

type CallArgs<'p> = (Span, &'p AVec<'p, Argument<'p>>);

type ObjectsAt<'p> = FxHashMap<Span, &'p Expression<'p>>;

fn objects_at<'p>(program: &'p Program<'p>, candidates: &[DeclaredObject]) -> ObjectsAt<'p> {
    let spans: Vec<Span> = candidates
        .iter()
        .map(|candidate| candidate.object)
        .collect();
    spans
        .iter()
        .copied()
        .zip(expressions_at(program, &spans))
        .filter_map(|(span, found)| Some((span, found?)))
        .collect()
}

fn own_keys<'p>(candidates: &[DeclaredObject], objects: &ObjectsAt<'p>) -> OwnKeys<'p> {
    candidates
        .iter()
        .filter_map(|candidate| {
            let Expression::ObjectExpression(object) = objects.get(&candidate.object)? else {
                return None;
            };
            let keys = object.properties.iter().filter_map(literal_key).collect();
            Some((candidate.symbol, keys))
        })
        .collect()
}

fn literal_key<'p>(property: &'p ObjectPropertyKind<'p>) -> Option<Cow<'p, str>> {
    match property {
        ObjectPropertyKind::ObjectProperty(property) => prop_name(&property.key),
        ObjectPropertyKind::SpreadProperty(_) => None,
    }
}

struct Located<'p, 'l> {
    program: &'p Program<'p>,
    calls: &'l FxHashMap<Span, CallArgs<'p>>,
    objects: &'l ObjectsAt<'p>,
    branches: OnceCell<Branches<'p>>,
    last_resort: bool,
}

impl<'p> Located<'p, '_> {
    fn branches(&self, scoping: &Scoping) -> &Branches<'p> {
        self.branches
            .get_or_init(|| predicate_branches(self.program, scoping))
    }
}

struct CallsAt<'p, 'w> {
    wanted: &'w FxHashSet<Span>,
    found: FxHashMap<Span, CallArgs<'p>>,
}

impl<'p> VisitJs<'p> for CallsAt<'p, '_> {
    fn visit_expression(&mut self, it: &Expression<'p>) {
        if self.found.len() == self.wanted.len() {
            return;
        }
        if let Expression::CallExpression(call) = it {
            let callee = call.callee.span();
            if !call.optional && self.wanted.contains(&callee) && !self.found.contains_key(&callee)
            {
                let call: &'p CallExpression<'p> = self.alloc(call);
                self.found.insert(callee, (call.span, &call.arguments));
            }
        }
        walk_js::walk_expression(self, it);
    }
}

fn calls_at<'p>(
    program: &'p Program<'p>,
    candidates: &[DeclaredObject],
    scanned: &FxHashMap<SymbolId, ObjectUses>,
) -> FxHashMap<Span, CallArgs<'p>> {
    let wanted: FxHashSet<Span> = candidates
        .iter()
        .filter_map(|candidate| scanned.get(&candidate.symbol))
        .flat_map(|uses| uses.reads.iter().map(|read| read.member_span))
        .collect();
    if wanted.is_empty() {
        return FxHashMap::default();
    }
    let mut at = CallsAt {
        wanted: &wanted,
        found: FxHashMap::default(),
    };
    at.visit_program(program);
    at.found
}

struct CandidatePlan<'a, 'p> {
    statement: Span,
    edits: Vec<PlannedEdit<'a, 'p>>,
    reads: usize,
    dead_statements: Vec<Span>,
    dead_kept: Vec<Span>,
}

#[derive(Default)]
struct ReadRefusals {
    uncalled: RepeatedSites,
    logical: RepeatedSites,
}

fn substitute_function<'a, 'p>(
    calls: &FxHashMap<Span, CallArgs<'p>>,
    function: &'p Function<'p>,
    read: &PropRead,
    cx: &mut Cx<'a, '_>,
    refusals: &mut ReadRefusals,
) -> Option<PlannedEdit<'a, 'p>> {
    let Some(&(call_span, arguments)) = calls.get(&read.member_span) else {
        refusals.uncalled.record(read.member_span, "");
        return None;
    };
    match call_site_is_safe(function, arguments, cx) {
        SiteSafety::Safe => {}
        SiteSafety::Refused(Refusal::LogicalArgument) => {
            refusals.logical.record(read.member_span, &read.name);
            return None;
        }
        SiteSafety::Refused(Refusal::Shape) => return None,
    }
    Some(PlannedEdit {
        span: call_span,
        expr: inline_site(function, arguments, &*cx)?,
        recipe: Some(Recipe {
            function,
            arguments,
        }),
    })
}

fn substitute_read<'a, 'p>(
    calls: &FxHashMap<Span, CallArgs<'p>>,
    value: &CffValue<'p, 'p>,
    read: &PropRead,
    cx: &mut Cx<'a, '_>,
    refusals: &mut ReadRefusals,
) -> Option<PlannedEdit<'a, 'p>> {
    match value {
        CffValue::Text(literal) => Some(PlannedEdit {
            span: read.member_span,
            expr: Expression::StringLiteral(oxc_allocator::Box::new_in(
                (*literal).clone_in(cx.allocator()),
                &*cx,
            )),
            recipe: None,
        }),
        CffValue::Function(function) => substitute_function(calls, function, read, cx, refusals),
    }
}

fn plan_candidate<'a, 'p>(
    located: &Located<'p, '_>,
    candidate: &DeclaredObject,
    uses: &ObjectUses,
    cx: &mut Cx<'a, '_>,
) -> Option<CandidatePlan<'a, 'p>> {
    let calls = located.calls;
    let props = located
        .objects
        .get(&candidate.object)
        .and_then(|object| forwarder_props(object, cx.opts.extended));
    let Some(props) = props else {
        cx.note(notes::CONTROL_FLOW_SHAPE_LOST, Some(candidate.object));
        return None;
    };
    let mut by_key = FxHashMap::default();
    for (key, value) in &props {
        by_key.entry(key.as_ref()).or_insert(value);
    }
    let nested = uses.reads.iter().filter_map(|read| {
        let value = by_key.get(read.name.as_str())?;
        matches!(value, CffValue::Function(_))
            .then(|| calls.get(&read.member_span).map(|(span, _)| *span))
            .flatten()
    });
    if nested_past_the_limit(nested) {
        cx.note(notes::CONTROL_FLOW_NEST_TOO_DEEP, Some(candidate.statement));
        return None;
    }
    let mut edits = Vec::with_capacity(uses.reads.len());
    let mut refusals = ReadRefusals::default();
    for read in &uses.reads {
        let Some(value) = by_key.get(read.name.as_str()).copied() else {
            cx.note(
                notes::control_flow_missing_prop(&read.name),
                Some(read.member_span),
            );
            continue;
        };
        if let Some(edit) = substitute_read(calls, value, read, cx, &mut refusals) {
            edits.push(edit);
        }
    }
    refusals.uncalled.emit(
        NoteKind::Refusal,
        |_| notes::CONTROL_FLOW_UNCALLED_FUNCTION_PROPERTY.to_string(),
        |total, _| notes::control_flow_uncalled_function_properties(total),
        cx,
    );
    emit_logical_refusals(refusals.logical, cx);
    Some(CandidatePlan {
        statement: candidate.statement,
        edits,
        reads: uses.reads.len(),
        dead_statements: Vec::new(),
        dead_kept: Vec::new(),
    })
}

struct Substitutable<'u> {
    uses: &'u ObjectUses,
    dead: Vec<Span>,
}

fn substitutable_uses<'u>(
    located: &Located<'_, '_>,
    candidate: &DeclaredObject,
    uses: &'u ObjectUses,
    cx: &mut Cx<'_, '_>,
) -> Option<Substitutable<'u>> {
    let constant = is_constant_binding(cx.scoping(), candidate.symbol);
    if !constant && !cx.opts.extended {
        return None;
    }
    if constant && uses.writes == 0 && uses.opaque == 0 {
        return Some(Substitutable {
            uses,
            dead: Vec::new(),
        });
    }
    if !cx.opts.extended || is_redeclared(cx.scoping(), candidate.symbol) {
        return None;
    }
    let props = located
        .objects
        .get(&candidate.object)
        .and_then(|object| forwarder_props(object, cx.opts.extended))?;
    let branches = located.branches(cx.scoping());
    let dead = dead_branch_parts(branches, candidate.symbol, &props, &*cx);
    if dead.is_empty() {
        return speculated_mutations(located, candidate, uses, cx).then_some(Substitutable {
            uses,
            dead: Vec::new(),
        });
    }
    let only_dead = !uses.reads.is_empty()
        && mutations_only_in_dead_parts(
            located.program,
            candidate.symbol,
            &dead,
            &mutation_spans(uses),
            cx.scoping(),
        );
    if !only_dead && !speculated_mutations(located, candidate, uses, cx) {
        cx.note(notes::CONTROL_FLOW_LIVE_MUTATION, Some(candidate.statement));
        return None;
    }
    let dead = dead
        .iter()
        .map(|part| part.span)
        .filter(|span| !span.is_empty())
        .collect();
    Some(Substitutable { uses, dead })
}

fn speculated_mutations(
    located: &Located<'_, '_>,
    candidate: &DeclaredObject,
    uses: &ObjectUses,
    cx: &Cx<'_, '_>,
) -> bool {
    if !cx.opts.unsafe_transforms
        || !speculates_escapes()
        || uses.reads.is_empty()
        || is_bound_outside(cx.scoping(), candidate.symbol)
    {
        return false;
    }
    let program = located.program;
    let must_wait = !located.last_resort && uses.keyed > 0 && !allows_keyed_guesses();
    let is_open = located.last_resort
        || passes_decoders_to_members(program)
        || controller_outlives_decoding(program, cx.scoping());
    if must_wait || !is_open {
        await_a_last_resort(true);
        return false;
    }
    let Some(mutations) = mutated_identifiers(program, uses) else {
        return false;
    };
    let spans: FxHashSet<Span> = mutations.iter().copied().collect();
    if spans.is_empty() || in_branches(program, cx.scoping(), &spans).len() != spans.len() {
        return false;
    }
    let mut deferred = vec![cx.scoping().symbol_span(candidate.symbol)];
    deferred.extend(mutations);
    if located.last_resort {
        note_last_guess();
    }
    if uses.keyed > 0 {
        note_keyed_guess(&deferred);
    }
    defer_escapes(&deferred);
    true
}

struct WrittenObjects<'w> {
    writes: &'w FxHashSet<Span>,
    found: Vec<Span>,
}

impl<'a> untwist_core::visit_js::VisitJs<'a> for WrittenObjects<'_> {
    untwist_core::hooks!(visit_member_expression);

    fn visit_member_expression(&mut self, it: &MemberExpression<'a>) {
        if self.writes.contains(&it.span()) {
            if let Expression::Identifier(object) = it.object().without_parentheses() {
                self.found.push(object.span);
            }
        }
        untwist_core::visit_js::walk_js::walk_member_expression(self, it);
    }
}

fn mutated_identifiers(program: &Program<'_>, uses: &ObjectUses) -> Option<Vec<Span>> {
    let writes: FxHashSet<Span> = uses.write_spans.iter().copied().collect();
    let mut search = WrittenObjects {
        writes: &writes,
        found: Vec::new(),
    };
    if !writes.is_empty() {
        untwist_core::visit_js::VisitJs::visit_program(&mut search, program);
    }
    if search.found.len() != uses.write_spans.len() {
        return None;
    }
    search.found.extend(uses.opaque_spans.iter().copied());
    Some(search.found)
}

#[derive(Default)]
struct Forwarders<'a> {
    calls: Vec<(&'a str, &'a str)>,
}

impl<'a> VisitJs<'a> for Forwarders<'a> {
    fn visit_function(&mut self, it: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        if let Some(pair) = forwarded_call(it) {
            self.calls.push(pair);
        }
        walk_js::walk_function(self, it, flags);
    }
}

fn forwarded_call<'a>(function: &Function<'a>) -> Option<(&'a str, &'a str)> {
    let name = function.id.as_ref()?.name.as_str();
    let [Statement::ReturnStatement(statement)] = function.body.as_ref()?.statements.as_slice()
    else {
        return None;
    };
    let Some(Expression::CallExpression(call)) = &statement.argument else {
        return None;
    };
    let Expression::Identifier(callee) = &call.callee else {
        return None;
    };
    Some((name, callee.name.as_str()))
}

fn is_decoder_name(name: &str) -> bool {
    untwist_core::machinery_name::decoder_index(name).is_some()
}

fn decoder_forwarders<'a>(program: &Program<'a>) -> FxHashSet<&'a str> {
    let mut search = Forwarders::default();
    search.visit_program(program);
    let mut names: FxHashSet<&'a str> = FxHashSet::default();
    let mut grown = true;
    while grown {
        grown = false;
        for (name, callee) in &search.calls {
            if (is_decoder_name(callee) || names.contains(callee)) && names.insert(name) {
                grown = true;
            }
        }
    }
    names
}

struct DecoderArguments<'n, 'a> {
    forwarders: &'n FxHashSet<&'a str>,
    found: bool,
}

impl<'a> VisitJs<'a> for DecoderArguments<'_, 'a> {
    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if self.found {
            return;
        }
        self.found = it.callee.without_parentheses().is_member_expression()
            && it.arguments.iter().any(|argument| {
                matches!(argument, Argument::Identifier(id)
                    if is_decoder_name(id.name.as_str())
                        || self.forwarders.contains(id.name.as_str()))
            });
        walk_js::walk_call_expression(self, it);
    }
}

fn passes_decoders_to_members(program: &Program<'_>) -> bool {
    let forwarders = decoder_forwarders(program);
    let mut search = DecoderArguments {
        forwarders: &forwarders,
        found: false,
    };
    search.visit_program(program);
    search.found
}

fn is_redeclared(scoping: &Scoping, symbol: SymbolId) -> bool {
    !scoping.symbol_redeclarations(symbol).is_empty()
}

fn mutation_spans(uses: &ObjectUses) -> Vec<Span> {
    uses.write_spans
        .iter()
        .chain(&uses.opaque_spans)
        .copied()
        .collect()
}

fn plan_declared_object<'a, 'p>(
    located: &Located<'p, '_>,
    candidate: &DeclaredObject,
    uses: &ObjectUses,
    order: &InitOrder,
    cx: &mut Cx<'a, '_>,
) -> Option<CandidatePlan<'a, 'p>> {
    let Substitutable { uses, dead } = substitutable_uses(located, candidate, uses, cx)?;
    if let Err(refused) = reads_are_initialised(&uses.reads, candidate.statement, order) {
        refuse_read_before_declaration(
            refused,
            candidate.symbol,
            candidate.statement,
            notes::CONTROL_FLOW_USE_BEFORE_INIT,
            cx,
        );
        return None;
    }
    let mut plan = plan_candidate(located, candidate, uses, cx)?;
    if !dead.is_empty() {
        let branches = located.branches(cx.scoping());
        let writes = dead_write_statements(branches, &mutation_spans(uses), &dead);
        plan.dead_statements = writes.statements;
        plan.dead_kept = writes.kept;
    }
    Some(plan)
}

fn collect_edits<'a>(
    program: &Program<'_>,
    plans: Vec<CandidatePlan<'a, '_>>,
    edits: &mut ExprEdits<'a>,
    removals: &mut StmtEdits<'a>,
    cx: &mut Cx<'a, '_>,
) {
    let mut plans = plans;
    let planned: Vec<Vec<PlannedEdit<'a, '_>>> = plans
        .iter_mut()
        .map(|plan| std::mem::take(&mut plan.edits))
        .collect();
    let substituted = insert_nested(program, planned, edits, &*cx);
    for (plan, substituted) in plans.into_iter().zip(substituted) {
        if substituted == plan.reads {
            removals.remove(plan.statement);
            for span in plan.dead_statements {
                removals.remove(span);
            }
            for span in plan.dead_kept {
                cx.progress(notes::CONTROL_FLOW_DEAD_WRITE_KEPT, Some(span));
            }
            continue;
        }
        cx.note(
            notes::control_flow_object_partial(substituted, plan.reads),
            Some(plan.statement),
        );
    }
}

fn scanned_candidates(
    program: &Program<'_>,
    candidates: &[DeclaredObject],
    cx: &Cx<'_, '_>,
) -> FxHashMap<SymbolId, ObjectUses> {
    let wanted: FxHashSet<SymbolId> = candidates
        .iter()
        .filter(|candidate| cx.opts.extended || is_constant_binding(cx.scoping(), candidate.symbol))
        .map(|candidate| candidate.symbol)
        .collect();
    if wanted.is_empty() {
        return FxHashMap::default();
    }
    scan_symbol_uses(program, cx.scoping(), &wanted).uses
}

pub(super) fn inline_declared_objects<'a>(
    program: &mut Program<'a>,
    last_resort: bool,
    cx: &mut Cx<'a, '_>,
) -> usize {
    await_a_last_resort(false);
    let mut candidates = collect_candidates(program, cx.opts.extended);
    if candidates.is_empty() {
        return 0;
    }
    let order = scan_init_order(program, cx);
    let mut scanned = scanned_candidates(program, &candidates, cx);
    #[cfg(debug_assertions)]
    crate::fused::check::record_order_and_uses("declared-objects", &order, &scanned);
    for candidate in &candidates {
        let unreferenced = is_constant_binding(cx.scoping(), candidate.symbol)
            && cx
                .scoping()
                .get_resolved_reference_ids(candidate.symbol)
                .is_empty();
        if unreferenced {
            scanned.entry(candidate.symbol).or_default();
        }
    }
    candidates.retain(|candidate| scanned.contains_key(&candidate.symbol));
    refuse_annex_b_bindings(
        &mut candidates,
        |found| (found.statement, [found.symbol]),
        program,
        cx,
    );
    refuse_dynamic_reach(&mut candidates, program, cx);
    let objects = objects_at(program, &candidates);
    let own_keys = own_keys(&candidates, &objects);
    count_handed_out_objects(program, cx.scoping(), &own_keys, &mut scanned);
    let calls = calls_at(program, &candidates, &scanned);
    let located = Located {
        program,
        calls: &calls,
        objects: &objects,
        branches: OnceCell::new(),
        last_resort,
    };
    let plans: Vec<CandidatePlan<'a, '_>> = candidates
        .iter()
        .filter_map(|candidate| {
            let uses = scanned.get(&candidate.symbol)?;
            plan_declared_object(&located, candidate, uses, &order, cx)
        })
        .collect();
    let mut edits = ExprEdits::new();
    let mut removals = StmtEdits::new();
    collect_edits(program, plans, &mut edits, &mut removals, cx);
    let wanted = edits.len() + removals.len();
    let applied = edits.apply(program, cx.allocator(), cx.scoping_mut())
        + removals.apply(program, cx.allocator(), cx.scoping_mut());
    if applied != wanted {
        cx.note(
            notes::planned_and_applied_edits(PASS, wanted, applied),
            None,
        );
    }
    applied
}
