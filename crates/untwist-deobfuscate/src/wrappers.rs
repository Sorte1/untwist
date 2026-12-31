use crate::skip_state;
use oxc_allocator::GetAllocator;
use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_str::Ident;
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::edit::{ExprEdits, StmtEdits};
use untwist_core::ast_util::prop::identifier_name;
use untwist_core::ast_util::rename::Renames;
use untwist_core::ast_util::scope::binding_symbol;
use untwist_core::ast_util::search::{expression_at, statement_at};
use untwist_core::pass::{Carried, Cx, Interest, Pass, Watch};
use untwist_core::semantic::{
    has_module_syntax, is_constant_binding, is_shared_global, observers, other_inputs_given,
    scope_hazard, write_reference_count, Observers,
};

use crate::alias_after_rotator::aliases_after_rotators;
use crate::alias_forms::{
    alias_source, decoders_ignore_this, deleted_span, literal_headed_identifier, member_reads,
    single_property_source, ObjectAlias,
};
use crate::bindings::{reference_symbol, resolved_symbol};
use crate::call_checks::call_checks_apply;
use crate::fused::{Fused, Member, Walk};
use crate::init_order::{
    constant_written, lend_order_with, note_overflow, sharing_mark, DeclarationSlot, LentOrder,
};
use crate::lazy_decoder::{
    callee_uses, lazy_shape, read_as_values, written_outside, CalleeUses, ValueReadFacts,
};
use crate::mutants::wrapper_guards_dropped;
use crate::notes;
use crate::proof::{has_with_statement, refuse_annex_b_bindings};
use crate::root_reach::reached_roots;
use crate::stamp::{find_stamped_named_remembered, is_unedited, original_name, DynamicScopes};
use crate::units::MachineryDepth;
use crate::wrapper_calls::inline_function_wrappers;
use crate::wrapper_immediate::inline_immediate_wrappers;
use crate::wrapper_speculation::{branched_writes_outside, outside_home, writes_of};

pub const ALIAS_FORM_CHECKS: &str = "inline-decoder-wrappers/alias-form-checks";

#[derive(Hash)]
pub struct AliasSite {
    pub symbol: SymbolId,
    pub source: SymbolId,
    pub statement: Span,
    pub expression: Option<Span>,
}

struct AliasSearch<'s> {
    scoping: &'s Scoping,
    keeps_machinery: bool,
    statement: Span,
    units: MachineryDepth,
    machinery: FxHashSet<SymbolId>,
    foreign: FxHashSet<SymbolId>,
    found: Vec<AliasSite>,
    forms: AliasForms,
}

#[derive(Default)]
struct AliasForms {
    objects: Vec<ObjectAlias>,
    sequences: Vec<(Span, SymbolId)>,
    deleted: FxHashSet<Span>,
}

impl AliasSearch<'_> {
    fn reference_symbol(&self, expr: &Expression<'_>) -> Option<SymbolId> {
        let Expression::Identifier(id) = expr else {
            return None;
        };
        let reference_id = id.reference_id.get()?;
        self.scoping.get_reference(reference_id).symbol_id()
    }

    fn claim(&mut self, symbol: Option<SymbolId>) {
        if let (true, Some(symbol)) = (self.units.inside(), symbol) {
            self.machinery.insert(symbol);
        }
    }
}

impl<'s> AliasSearch<'s> {
    fn new(scoping: &'s Scoping) -> Self {
        Self {
            scoping,
            keeps_machinery: false,
            statement: Span::empty(0),
            units: MachineryDepth::every_unit(),
            machinery: FxHashSet::default(),
            foreign: FxHashSet::default(),
            found: Vec::new(),
            forms: AliasForms::default(),
        }
    }

    fn finish(self) -> Vec<AliasSite> {
        self.finish_with_forms().0
    }

    fn finish_with_forms(self) -> (Vec<AliasSite>, AliasForms) {
        let Self {
            machinery,
            foreign,
            mut found,
            keeps_machinery,
            mut forms,
            ..
        } = self;
        if !keeps_machinery {
            found
                .retain(|site| !machinery.contains(&site.symbol) || foreign.contains(&site.symbol));
            forms
                .objects
                .retain(|site| !machinery.contains(&site.symbol));
        }
        (found, forms)
    }
}

impl<'a> Member<'a> for AliasSearch<'_> {
    type Saved = (bool, Span);

    #[inline(always)]
    fn enter_statement(&mut self, it: &Statement<'a>) -> (bool, Span) {
        let entered = self.units.enter(it);
        let outer = std::mem::replace(&mut self.statement, it.span());
        (entered, outer)
    }

    #[inline(always)]
    fn leave_statement(&mut self, (entered, outer): (bool, Span)) {
        self.statement = outer;
        self.units.leave(entered);
    }

    #[inline(always)]
    fn enter_expression(&mut self, it: &Expression<'a>) -> Option<(bool, Span)> {
        if let Some(span) = deleted_span(it) {
            self.forms.deleted.insert(span);
        }
        if let (Expression::SequenceExpression(sequence), Some(id)) =
            (it, literal_headed_identifier(it))
        {
            if let Some(symbol) = id
                .reference_id
                .get()
                .and_then(|id| self.scoping.get_reference(id).symbol_id())
            {
                self.forms.sequences.push((sequence.span, symbol));
            }
        }
        Some((false, Span::default()))
    }

    #[inline(always)]
    fn binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.claim(it.symbol_id.get());
    }

    #[inline(always)]
    fn identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let Some(reference) = it
            .reference_id
            .get()
            .map(|id| self.scoping.get_reference(id))
        else {
            return;
        };
        if reference.is_write() {
            self.claim(reference.symbol_id());
        }
    }

    #[inline(always)]
    fn enter_variable_declarator(&mut self, it: &VariableDeclarator<'a>) -> (bool, Span) {
        let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) else {
            return (false, Span::default());
        };
        let Some(symbol) = id.symbol_id.get() else {
            return (false, Span::default());
        };
        if let Some(source) = alias_source(init, self.scoping) {
            if self.units.foreign(self.scoping.symbol_name(source)) {
                self.foreign.insert(symbol);
            }
            self.found.push(AliasSite {
                symbol,
                source,
                statement: self.statement,
                expression: None,
            });
        } else if let Some((source, key)) = single_property_source(init, self.scoping) {
            self.forms.objects.push(ObjectAlias {
                symbol,
                source,
                statement: self.statement,
                key,
            });
        }
        (false, Span::default())
    }

    #[inline(always)]
    fn assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if it.operator != AssignmentOperator::Assign {
            return;
        }
        let AssignmentTarget::AssignmentTargetIdentifier(target) = &it.left else {
            return;
        };
        let target_symbol = target
            .reference_id
            .get()
            .and_then(|id| self.scoping.get_reference(id).symbol_id());
        if let (Some(symbol), Some(source)) = (target_symbol, self.reference_symbol(&it.right)) {
            self.found.push(AliasSite {
                symbol,
                source,
                statement: self.statement,
                expression: Some(it.span),
            });
        }
    }
}

pub fn collect_alias_sites(program: &Program<'_>, scoping: &Scoping) -> Vec<AliasSite> {
    let mut walk = Walk(AliasSearch::new(scoping));
    walk.visit_program(program);
    walk.0.finish()
}

fn single_declarator_statement(stmt: &Statement<'_>) -> Option<(SymbolId, Span)> {
    let Statement::VariableDeclaration(declaration) = stmt else {
        return None;
    };
    if declaration.declarations.len() != 1 {
        return None;
    }
    let declarator = declaration.declarations.first()?;
    Some((binding_symbol(&declarator.id)?, stmt.span()))
}

#[derive(Default)]
struct DeclarationSearch {
    found: FxHashMap<SymbolId, Span>,
    counts: FxHashMap<SymbolId, usize>,
    initialised: FxHashSet<SymbolId>,
    members: FxHashSet<Span>,
}

impl<'a> Member<'a> for DeclarationSearch {
    type Saved = ();

    #[inline(always)]
    fn enter_statements(&mut self, it: &AVec<'a, Statement<'a>>) {
        for statement in it {
            if single_declarator_statement(statement).is_some() {
                self.members.insert(statement.span());
            }
        }
    }

    #[inline(always)]
    fn enter_statement(&mut self, it: &Statement<'a>) {
        if let Some((symbol, span)) = single_declarator_statement(it) {
            self.found.insert(symbol, span);
        }
    }

    #[inline(always)]
    fn enter_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let Some(symbol) = binding_symbol(&it.id) {
            *self.counts.entry(symbol).or_default() += 1;
            if it.init.is_some() {
                self.initialised.insert(symbol);
            }
        }
    }
}

fn alias_scans(
    program: &Program<'_>,
    cx: &mut Cx<'_, '_>,
    (shares, keeps_machinery): (bool, bool),
    decoder_units: FxHashMap<usize, usize>,
) -> (Vec<AliasSite>, AliasForms, DeclarationSearch, LentOrder) {
    let mark = sharing_mark(shares, program, cx);
    let (order, (sites, forms), declarations) = {
        let scoping = cx.scoping();
        let search = AliasSearch {
            keeps_machinery,
            units: MachineryDepth::owned_by(decoder_units),
            ..AliasSearch::new(scoping)
        };
        let member = Fused::new(search, DeclarationSearch::default());
        let found = lend_order_with(mark, program, scoping, member);
        let member = found.member;
        (found.order, member.first.finish_with_forms(), member.second)
    };
    note_overflow(&order, cx);
    (sites, forms, declarations, order)
}

fn is_bare_statement(program: &Program<'_>, statement: Span, expression: Span) -> bool {
    let Some(Statement::ExpressionStatement(stmt)) = statement_at(program, statement) else {
        return false;
    };
    stmt.expression.span() == expression
}

#[derive(Default)]
struct VariablePlan<'a> {
    aliases: FxHashMap<SymbolId, Ident<'a>>,
    chosen: Vec<(SymbolId, Span, Option<Span>)>,
    self_assignments: Vec<(Span, Span)>,
    decoders: FxHashSet<SymbolId>,
    declarations: FxHashMap<SymbolId, Span>,
    rejected: Vec<(Span, &'static str)>,
    budget: Vec<(Span, SymbolId)>,
    objects: Vec<(Span, Vec<Span>, Ident<'a>)>,
    collapses: Vec<(Span, Ident<'a>)>,
    kept_statements: FxHashSet<Span>,
    globally_reached: FxHashSet<SymbolId>,
}

struct DecoderTargets<'a> {
    names: FxHashMap<SymbolId, Ident<'a>>,
    lazy: FxHashMap<SymbolId, bool>,
    homes: FxHashMap<SymbolId, ScopeId>,
    speculated: Vec<Ident<'a>>,
    units: FxHashMap<usize, usize>,
}

fn decoder_targets<'a>(program: &Program<'_>, cx: &Cx<'a, '_>) -> DecoderTargets<'a> {
    let stamped = find_stamped_named_remembered(program, cx.scoping(), is_unedited(cx));
    let mut targets: FxHashMap<SymbolId, Ident<'a>> = FxHashMap::default();
    let mut homes: FxHashMap<SymbolId, Span> = FxHashMap::default();
    let mut functions: FxHashMap<SymbolId, &Function<'_>> = FxHashMap::default();
    for decoder in &stamped.decoders {
        if let Some(symbol) = decoder.symbol {
            targets.insert(symbol, Ident::from_str_in(decoder.name, cx));
            homes.insert(symbol, decoder.statement);
            functions.insert(symbol, decoder.function);
        }
    }
    let writes = home_writes(program, cx, &homes);
    for symbol in writes.outside {
        targets.remove(&symbol);
    }
    let speculating = !cx.opts.nested_root && crate::legacy_reach::speculates_lazy_aliases();
    let mut lazy = FxHashMap::default();
    let mut speculated = Vec::new();
    let mut sources: Vec<(SymbolId, Vec<SymbolId>)> = Vec::new();
    for (symbol, inside) in writes.inside {
        let shape = functions
            .get(&symbol)
            .and_then(|function| lazy_shape(function, symbol, cx.scoping()));
        match shape {
            Some(shape) if inside == [shape.self_write] => {
                let guessed = speculating && !shape.stateless;
                if let (true, Some(name)) = (guessed, targets.get(&symbol)) {
                    speculated.push(*name);
                }
                lazy.insert(symbol, shape.stateless || guessed);
                sources.push((symbol, shape.arrays));
            }
            _ => {
                targets.remove(&symbol);
            }
        }
    }
    let (homes, refused) = lazy_homes(&stamped, &sources);
    for symbol in refused
        .into_iter()
        .chain(rewritten_arrays(cx.scoping(), &stamped, &sources))
    {
        targets.remove(&symbol);
    }
    lazy.retain(|symbol, _| targets.contains_key(symbol));
    let units = match cx.opts.unsafe_transforms && stamped.arrays.len() > 1 {
        true => crate::bridge::decoder_units_in(&stamped),
        false => FxHashMap::default(),
    };
    DecoderTargets {
        names: targets,
        lazy,
        homes,
        speculated,
        units,
    }
}

fn lazy_homes(
    stamped: &crate::stamp::Stamped<'_>,
    sources: &[(SymbolId, Vec<SymbolId>)],
) -> (FxHashMap<SymbolId, ScopeId>, Vec<SymbolId>) {
    let homes_of = |found: &[crate::stamp::StampedFn<'_>]| -> FxHashMap<SymbolId, ScopeId> {
        found
            .iter()
            .filter_map(|unit| Some((unit.symbol?, unit.function.scope_id.get()?)))
            .collect()
    };
    let decoder_homes = homes_of(&stamped.decoders);
    let array_homes = homes_of(&stamped.arrays);
    let mut homes = FxHashMap::default();
    let mut refused = Vec::new();
    for (symbol, arrays) in sources {
        match decoder_homes.get(symbol) {
            Some(home) if arrays.iter().all(|array| array_homes.contains_key(array)) => {
                homes.insert(*symbol, *home);
            }
            _ => refused.push(*symbol),
        }
    }
    (homes, refused)
}

fn rewritten_arrays(
    scoping: &Scoping,
    stamped: &crate::stamp::Stamped<'_>,
    sources: &[(SymbolId, Vec<SymbolId>)],
) -> Vec<SymbolId> {
    let written = |array: &SymbolId| {
        stamped
            .arrays
            .iter()
            .filter(|unit| unit.symbol == Some(*array))
            .filter_map(|unit| unit.function.scope_id.get())
            .any(|home| written_outside(scoping, *array, home))
    };
    sources
        .iter()
        .filter(|(_, arrays)| arrays.iter().any(written))
        .map(|(symbol, _)| *symbol)
        .collect()
}

#[derive(Default)]
struct HomeWrites {
    outside: Vec<SymbolId>,
    inside: FxHashMap<SymbolId, Vec<Span>>,
}

fn home_writes(
    program: &Program<'_>,
    cx: &Cx<'_, '_>,
    homes: &FxHashMap<SymbolId, Span>,
) -> HomeWrites {
    let scoping = cx.scoping();
    let written: FxHashSet<SymbolId> = homes
        .keys()
        .copied()
        .filter(|symbol| {
            scoping
                .get_resolved_reference_ids(*symbol)
                .iter()
                .any(|reference| scoping.get_reference(*reference).is_write())
        })
        .collect();
    if written.is_empty() {
        return HomeWrites::default();
    }
    let mut found = HomeWrites::default();
    let mut outside: Vec<(SymbolId, Span)> = Vec::new();
    for (symbol, span) in writes_of(program, scoping, &written) {
        match outside_home(homes, symbol, span) {
            true => outside.push((symbol, span)),
            false => found.inside.entry(symbol).or_default().push(span),
        }
    }
    if outside.is_empty() {
        return found;
    }
    let speculated = match cx.opts.unsafe_transforms && crate::legacy_reach::speculates_escapes() {
        true => branched_writes_outside(program, scoping, &written, homes),
        false => FxHashMap::default(),
    };
    let mut search = SelfAssignments {
        scoping,
        decoders: &written,
        statement: Span::empty(0),
        found: Vec::new(),
    };
    search.visit_program(program);
    let unchanged: FxHashSet<u32> = search
        .found
        .iter()
        .map(|(_, expression)| expression.start)
        .collect();
    found.outside = outside
        .into_iter()
        .filter(|(symbol, span)| {
            !unchanged.contains(&span.start) && !speculated.contains_key(symbol)
        })
        .map(|(symbol, _)| symbol)
        .collect();
    found
}

fn alias_target<'a>(
    site: &AliasSite,
    targets: &FxHashMap<SymbolId, Ident<'a>>,
    plan: &VariablePlan<'a>,
) -> Option<Ident<'a>> {
    if site.symbol == site.source || plan.aliases.contains_key(&site.symbol) {
        return None;
    }
    targets
        .get(&site.source)
        .or_else(|| plan.aliases.get(&site.source))
        .copied()
}

struct AliasFacts {
    declarations: DeclarationSearch,
    self_writes: FxHashMap<SymbolId, Vec<Span>>,
    order: LentOrder,
    branched: FxHashMap<SymbolId, Vec<Span>>,
    lazy: LazyFacts,
    after_rotators: FxHashSet<Span>,
}

#[derive(Default)]
struct LazyFacts {
    decoders: FxHashMap<SymbolId, bool>,
    blocked: FxHashSet<SymbolId>,
    member_callees: FxHashSet<Span>,
    holders: Vec<SymbolId>,
}

impl LazyFacts {
    fn of(
        program: &Program<'_>,
        scoping: &Scoping,
        (mut decoders, homes): (FxHashMap<SymbolId, bool>, FxHashMap<SymbolId, ScopeId>),
        (sites, objects): (&[AliasSite], &[ObjectAlias]),
        roots_shared: bool,
    ) -> Self {
        let held: Vec<(SymbolId, SymbolId)> = sites
            .iter()
            .filter(|site| site.symbol != site.source)
            .map(|site| (site.symbol, site.source))
            .chain(objects.iter().map(|object| (object.symbol, object.source)))
            .filter(|(_, source)| decoders.contains_key(source))
            .collect();
        if held.is_empty() {
            return Self {
                decoders,
                ..Self::default()
            };
        }
        let held_homes: FxHashMap<SymbolId, ScopeId> = held
            .iter()
            .filter_map(|(_, source)| homes.get(source).map(|home| (*source, *home)))
            .collect();
        let unhomed = held
            .iter()
            .map(|(_, source)| *source)
            .filter(|source| !held_homes.contains_key(source));
        let reads = read_as_values(program, scoping, &held_homes);
        let candidates: FxHashSet<SymbolId> = sites
            .iter()
            .filter(|site| site.symbol != site.source)
            .map(|site| site.symbol)
            .chain(objects.iter().map(|object| object.symbol))
            .chain(reads.copies.iter().filter_map(|(to, _)| *to))
            .collect();
        let uses = callee_uses(program, scoping, &candidates, &reads.discarded);
        let holders = decoder_holders(&candidates, &uses);
        let held_objects: Vec<&ObjectAlias> = objects
            .iter()
            .filter(|object| decoders.contains_key(&object.source))
            .collect();
        let held_sites = &held[..held.len() - held_objects.len()];
        let observed = observed_sources(
            (program, scoping, roots_shared),
            (&reads, &uses),
            held_sites,
            &held_objects,
        );
        for source in observed.into_iter().chain(unhomed) {
            decoders.insert(source, false);
        }
        let blocked = held
            .iter()
            .filter(|(symbol, source)| {
                decoders.get(source) == Some(&false) || !uses.callee_only.contains(symbol)
            })
            .map(|(symbol, _)| *symbol)
            .collect();
        Self {
            decoders,
            blocked,
            member_callees: uses.member_callees,
            holders,
        }
    }

    fn blocks_members(&self, source: SymbolId, members: &[Span]) -> bool {
        match self.decoders.get(&source) {
            None => false,
            Some(false) => true,
            Some(true) => members
                .iter()
                .any(|member| !self.member_callees.contains(member)),
        }
    }
}

fn decoder_holders(candidates: &FxHashSet<SymbolId>, uses: &CalleeUses) -> Vec<SymbolId> {
    let mut holders: Vec<SymbolId> = candidates
        .iter()
        .flat_map(|symbol| uses.reach(*symbol))
        .collect();
    holders.sort_unstable();
    holders.dedup();
    holders
}

fn read_by_another_input(
    program: &Program<'_>,
    scoping: &Scoping,
    roots_shared: bool,
    symbol: SymbolId,
) -> bool {
    scoping.symbol_scope_id(symbol) == scoping.root_scope_id()
        && !program.source_type.is_module()
        && (roots_shared
            || is_shared_global(scoping.symbol_name(symbol))
            || original_name(program.source_text, scoping, symbol).is_some_and(is_shared_global))
}

fn observed_sources(
    (program, scoping, roots_shared): (&Program<'_>, &Scoping, bool),
    (reads, uses): (&ValueReadFacts, &CalleeUses),
    sites: &[(SymbolId, SymbolId)],
    objects: &[&ObjectAlias],
) -> FxHashSet<SymbolId> {
    let object_pairs: FxHashSet<(SymbolId, SymbolId)> = objects
        .iter()
        .map(|object| (object.symbol, object.source))
        .collect();
    let dynamic = DynamicScopes::of(scoping);
    let hidden = |symbol: SymbolId| {
        uses.reach(symbol).into_iter().any(|reached| {
            reads.parameters.contains(&reached)
                || reads.exported.contains(&reached)
                || dynamic.refusal(scoping, reached).is_some()
                || read_by_another_input(program, scoping, roots_shared, reached)
        })
    };
    let stray = reads
        .copies
        .iter()
        .filter(|(to, source)| match to {
            None => true,
            Some(to) if object_pairs.contains(&(*to, *source)) => false,
            Some(to) => !uses.callee_only.contains(to) || hidden(*to),
        })
        .map(|(_, source)| *source);
    let loose_aliases = sites
        .iter()
        .filter(|(symbol, _)| !uses.callee_only.contains(symbol) || hidden(*symbol))
        .map(|(_, source)| *source);
    let loose_objects = objects_read_apart(program, scoping, objects, &uses.member_callees)
        .into_iter()
        .chain(
            objects
                .iter()
                .filter(|object| hidden(object.symbol))
                .map(|object| object.source),
        );
    reads
        .found
        .iter()
        .copied()
        .chain(stray)
        .chain(loose_aliases)
        .chain(loose_objects)
        .collect()
}

fn objects_read_apart(
    program: &Program<'_>,
    scoping: &Scoping,
    objects: &[&ObjectAlias],
    member_callees: &FxHashSet<Span>,
) -> Vec<SymbolId> {
    if objects.is_empty() {
        return Vec::new();
    }
    let mut wanted: FxHashMap<SymbolId, &str> = FxHashMap::default();
    let mut repeated: FxHashSet<SymbolId> = FxHashSet::default();
    for object in objects {
        if wanted.insert(object.symbol, object.key.as_str()).is_some() {
            repeated.insert(object.symbol);
        }
    }
    let reads = member_reads(program, scoping, &wanted, true);
    objects
        .iter()
        .filter(|object| {
            repeated.contains(&object.symbol)
                || !reads.get(&object.symbol).is_some_and(|members| {
                    members.iter().all(|member| member_callees.contains(member))
                })
        })
        .map(|object| object.source)
        .collect()
}

#[cfg(debug_assertions)]
fn alias_facts_digest(sites: &[AliasSite], declarations: &DeclarationSearch, order: u64) -> u64 {
    use crate::fused::check;
    let found = check::sorted(
        declarations
            .found
            .iter()
            .map(|(symbol, span)| (symbol.index(), *span)),
    );
    let counts = check::sorted(
        declarations
            .counts
            .iter()
            .map(|(symbol, count)| (symbol.index(), *count)),
    );
    let initialised = check::sorted(
        declarations
            .initialised
            .iter()
            .map(|symbol| (symbol.index(), ())),
    );
    let members = check::sorted(
        declarations
            .members
            .iter()
            .map(|span| ((span.start, span.end), ())),
    );
    check::digest_of(&(sites, (found, counts, initialised, members), order))
}

#[cfg(debug_assertions)]
fn record_alias_facts(sites: &[AliasSite], facts: &AliasFacts) {
    use crate::fused::check;
    if check::active() {
        let digest = alias_facts_digest(sites, &facts.declarations, facts.order.digest());
        check::record("alias-facts", digest);
    }
}

#[cfg(all(debug_assertions, feature = "test-hooks"))]
pub(crate) fn fused_and_separate_alias_facts(
    program: &Program<'_>,
    scoping: &Scoping,
) -> (u64, u64) {
    let member = Fused::new(AliasSearch::new(scoping), DeclarationSearch::default());
    let (order, member) = crate::init_order::try_scan_init_order_with(program, scoping, member);
    let order = order.map_or(0, |order| order.digest());
    let fused = alias_facts_digest(&member.first.finish(), &member.second, order);
    let mut declarations = Walk(DeclarationSearch::default());
    declarations.visit_program(program);
    let order =
        crate::init_order::try_scan_init_order(program, scoping).map_or(0, |order| order.digest());
    let separate = alias_facts_digest(
        &collect_alias_sites(program, scoping),
        &declarations.0,
        order,
    );
    (fused, separate)
}

fn self_write_counts(program: &Program<'_>, sites: &[AliasSite]) -> FxHashMap<SymbolId, Vec<Span>> {
    let mut counts: FxHashMap<SymbolId, Vec<Span>> = FxHashMap::default();
    for site in sites {
        let Some(expression) = site.expression else {
            continue;
        };
        if site.symbol != site.source {
            continue;
        }
        let entry = counts.entry(site.symbol).or_default();
        if is_bare_statement(program, site.statement, expression) {
            entry.push(site.statement);
        } else {
            entry.push(Span::empty(0));
        }
    }
    counts
}

fn removed_self_assignments(
    site: &AliasSite,
    facts: &AliasFacts,
    slot: DeclarationSlot,
) -> FxHashSet<usize> {
    facts
        .self_writes
        .get(&site.symbol)
        .into_iter()
        .flatten()
        .filter_map(|statement| facts.order.declaration_slot(*statement))
        .filter(|other| other.same_list(slot))
        .map(DeclarationSlot::index)
        .collect()
}

fn reads_before_the_alias(site: &AliasSite, facts: &AliasFacts) -> bool {
    let Some(slot) = facts.order.declaration_slot(site.statement) else {
        return true;
    };
    let ignored = removed_self_assignments(site, facts, slot);
    !facts
        .order
        .symbol_is_initialised_before_use(slot, site.symbol, &ignored)
}

fn is_never_written(scoping: &Scoping, symbol: SymbolId) -> bool {
    is_constant_binding(scoping, symbol) && !constant_written(scoping, symbol)
}

fn rejection(site: &AliasSite, facts: &AliasFacts, scoping: &Scoping) -> Option<&'static str> {
    if reads_before_the_alias(site, facts) && !facts.after_rotators.contains(&site.statement) {
        return Some(notes::WRAPPER_ALIAS_READ_BEFORE_THE_ALIAS);
    }
    let declarations = &facts.declarations;
    if !scoping.symbol_redeclarations(site.symbol).is_empty() {
        return Some(notes::WRAPPER_ALIAS_NOT_REMOVABLE);
    }
    let Some(declaration) = declarations.found.get(&site.symbol) else {
        return Some(notes::WRAPPER_ALIAS_NOT_REMOVABLE);
    };
    if declarations.counts.get(&site.symbol) != Some(&1)
        || !declarations.members.contains(declaration)
    {
        return Some(notes::WRAPPER_ALIAS_NOT_REMOVABLE);
    }
    if site.expression.is_none() {
        if *declaration != site.statement {
            return Some(notes::WRAPPER_ALIAS_NOT_REMOVABLE);
        }
        let speculated = facts.branched.contains_key(&site.symbol);
        return (!speculated && !is_never_written(scoping, site.symbol))
            .then_some(notes::WRAPPER_ALIAS_NOT_CONSTANT);
    }
    if declarations.initialised.contains(&site.symbol) {
        return Some(notes::WRAPPER_ALIAS_ALREADY_INITIALISED);
    }
    let self_writes = facts.self_writes.get(&site.symbol).map_or(0, Vec::len);
    let branched = facts.branched.get(&site.symbol).map_or(0, Vec::len);
    (write_reference_count(scoping, site.symbol) != self_writes + branched + 1)
        .then_some(notes::WRAPPER_ALIAS_EXTRA_WRITES)
}

fn collect_leftovers<'a>(
    sites: &[AliasSite],
    targets: &FxHashMap<SymbolId, Ident<'a>>,
    facts: &AliasFacts,
    scoping: &Scoping,
    plan: &mut VariablePlan<'a>,
) {
    let mut noted: FxHashSet<SymbolId> = FxHashSet::default();
    for site in sites {
        if site.symbol == site.source {
            let renamed = plan.aliases.contains_key(&site.symbol);
            if let (true, Some(expression)) = (renamed, site.expression) {
                plan.self_assignments.push((site.statement, expression));
            }
            continue;
        }
        let known = targets.contains_key(&site.source) || plan.aliases.contains_key(&site.source);
        if !known || plan.aliases.contains_key(&site.symbol) {
            continue;
        }
        let mark = facts.order.budget_exhausted();
        let lazy = facts
            .lazy
            .blocked
            .contains(&site.symbol)
            .then_some(notes::WRAPPER_ALIAS_LAZY_DECODER);
        if let Some(reason) = rejection(site, facts, scoping).or(lazy) {
            if noted.insert(site.symbol) {
                let span = site.expression.unwrap_or(site.statement);
                plan.rejected.push((span, reason));
                if facts.order.budget_exhausted() > mark {
                    plan.budget.push((span, site.symbol));
                }
            }
        }
    }
}

fn wrapper_targets<'a>(cx: &Cx<'a, '_>, kept: &[SymbolId]) -> FxHashMap<SymbolId, Ident<'a>> {
    let scoping = cx.scoping();
    let guarded = !wrapper_guards_dropped();
    if guarded && scope_hazard(scoping).is_some() {
        return FxHashMap::default();
    }
    kept.iter()
        .copied()
        .filter(|symbol| !guarded || bound_once_in_a_var_scope(scoping, *symbol))
        .map(|symbol| (symbol, Ident::from_str_in(scoping.symbol_name(symbol), cx)))
        .collect()
}

fn bound_once_in_a_var_scope(scoping: &Scoping, symbol: SymbolId) -> bool {
    is_constant_binding(scoping, symbol)
        && scoping
            .scope_flags(scoping.symbol_scope_id(symbol))
            .is_var()
}

fn name_reaches(scoping: &Scoping, from: ScopeId, target: SymbolId) -> bool {
    let home = scoping.symbol_scope_id(target);
    let name = scoping.symbol_ident(target);
    for scope in scoping.scope_ancestors(from) {
        if scope == home {
            return true;
        }
        if scoping.get_binding(scope, name).is_some() {
            return false;
        }
    }
    false
}

fn in_target_scope(
    scoping: &Scoping,
    site: &AliasSite,
    targets: &FxHashMap<SymbolId, Ident<'_>>,
) -> bool {
    if wrapper_guards_dropped() || !targets.contains_key(&site.source) {
        return true;
    }
    scoping
        .get_resolved_reference_ids(site.symbol)
        .iter()
        .all(|reference| {
            let from = scoping.get_reference(*reference).scope_id();
            name_reaches(scoping, from, site.source)
        })
}

enum AliasTargets<'k> {
    Decoders,
    Wrappers(&'k [SymbolId]),
}

fn variable_alias_plan<'a>(
    program: &Program<'_>,
    cx: &mut Cx<'a, '_>,
    shares: bool,
    wanted: AliasTargets<'_>,
) -> VariablePlan<'a> {
    let mut plan = VariablePlan::default();
    let (mut targets, lazy, speculated, units, keeps_machinery) = match wanted {
        AliasTargets::Decoders => {
            let found = decoder_targets(program, cx);
            let lazy = (found.lazy, found.homes);
            (found.names, lazy, found.speculated, found.units, false)
        }
        AliasTargets::Wrappers(kept) => {
            let targets = wrapper_targets(cx, kept);
            let lazy = (FxHashMap::default(), FxHashMap::default());
            (targets, lazy, Vec::new(), FxHashMap::default(), true)
        }
    };
    if targets.is_empty() {
        return plan;
    }
    if !keeps_machinery {
        plan.decoders = targets.keys().copied().collect();
    }

    let (mut sites, forms, declarations, order) = alias_scans(
        program,
        cx,
        (shares && !keeps_machinery, keeps_machinery),
        units,
    );
    if call_checks_apply(cx.opts) {
        let site = |site: &AliasSite| (site.statement, [site.symbol]);
        refuse_annex_b_bindings(&mut sites, site, program, cx);
    }
    if keeps_machinery {
        let scoping = cx.scoping();
        sites.retain(|site| in_target_scope(scoping, site, &targets));
    }
    let branched = branched_alias_writes(program, cx, &sites);
    let lazy = match lazy.0.is_empty() {
        true => LazyFacts::default(),
        false => LazyFacts::of(
            program,
            cx.scoping(),
            lazy,
            (&sites, &forms.objects),
            roots_shared(program, cx),
        ),
    };
    let mut facts = AliasFacts {
        declarations,
        self_writes: self_write_counts(program, &sites),
        order,
        branched,
        lazy,
        after_rotators: FxHashSet::default(),
    };
    if !keeps_machinery {
        let refused: Vec<&AliasSite> = sites
            .iter()
            .filter(|site| site.symbol != site.source && targets.contains_key(&site.source))
            .filter(|site| reads_before_the_alias(site, &facts))
            .collect();
        facts.after_rotators = aliases_after_rotators(program, cx, &refused, &facts.order);
    }
    #[cfg(debug_assertions)]
    record_alias_facts(&sites, &facts);
    choose_aliases(&sites, &targets, &facts, cx.scoping(), &mut plan);
    if refuse_globally_reached(
        program,
        cx,
        (&forms.objects, &facts.lazy.holders),
        &mut targets,
        &mut plan,
    ) {
        choose_aliases(&sites, &targets, &facts, cx.scoping(), &mut plan);
    }

    collect_leftovers(&sites, &targets, &facts, cx.scoping(), &mut plan);
    let checked = !cx.opts.rule_disabled(ALIAS_FORM_CHECKS);
    if !keeps_machinery && checked && keeps_script_global_aliases(program, cx) {
        plan.kept_statements = script_global_statements(&sites, &forms.objects, cx.scoping());
        drop_unread_kept_aliases(program, &mut plan, cx.scoping());
    }
    if !keeps_machinery {
        plan.objects = object_rewrites(program, &forms.objects, &targets, &facts, cx, &mut plan);
    }
    plan.collapses = sequence_collapses(&forms, &targets, &plan, cx.scoping(), checked);
    defer_branched_writes(&plan, &facts.branched);
    defer_speculated_lazy_decoders(&plan, &speculated);
    plan.declarations = facts.declarations.found;
    plan
}

fn roots_shared(program: &Program<'_>, cx: &Cx<'_, '_>) -> bool {
    cx.opts.nested_root
        && other_inputs_given()
        && !program.source_type.is_module()
        && !untwist_core::semantic::is_commonjs(program)
}

fn defer_speculated_lazy_decoders(plan: &VariablePlan<'_>, speculated: &[Ident<'_>]) {
    let used: Vec<String> = speculated
        .iter()
        .filter(|name| {
            plan.aliases.values().any(|target| target == *name)
                || plan.objects.iter().any(|(_, _, target)| target == *name)
        })
        .map(|name| name.to_string())
        .collect();
    if !used.is_empty() {
        crate::legacy_reach::defer_lazy_aliases(used);
    }
}

fn constants_assigned_to_themselves(sites: &[AliasSite], scoping: &Scoping) -> FxHashSet<SymbolId> {
    sites
        .iter()
        .filter(|site| site.symbol == site.source && constant_written(scoping, site.symbol))
        .map(|site| site.symbol)
        .collect()
}

fn branched_alias_writes(
    program: &Program<'_>,
    cx: &Cx<'_, '_>,
    sites: &[AliasSite],
) -> FxHashMap<SymbolId, Vec<Span>> {
    if !cx.opts.unsafe_transforms || !crate::legacy_reach::speculates_escapes() {
        return FxHashMap::default();
    }
    let scoping = cx.scoping();
    let mut homes: FxHashMap<SymbolId, Span> = FxHashMap::default();
    let mut candidates: FxHashSet<SymbolId> = FxHashSet::default();
    let throwing = constants_assigned_to_themselves(sites, scoping);
    for site in sites.iter().filter(|site| site.symbol != site.source) {
        if is_never_written(scoping, site.symbol) || throwing.contains(&site.symbol) {
            continue;
        }
        candidates.insert(site.symbol);
        let first_write = site
            .expression
            .filter(|_| !constant_written(scoping, site.symbol));
        if let Some(expression) = first_write {
            homes.entry(site.symbol).or_insert(expression);
        }
    }
    if candidates.is_empty() {
        return FxHashMap::default();
    }
    branched_writes_outside(program, scoping, &candidates, &homes)
}

fn defer_branched_writes(plan: &VariablePlan<'_>, branched: &FxHashMap<SymbolId, Vec<Span>>) {
    let spans: Vec<Span> = plan
        .chosen
        .iter()
        .filter_map(|(symbol, _, _)| branched.get(symbol))
        .flatten()
        .copied()
        .collect();
    if !spans.is_empty() {
        crate::legacy_reach::defer_escapes(&spans);
    }
}

fn choose_aliases<'a>(
    sites: &[AliasSite],
    targets: &FxHashMap<SymbolId, Ident<'a>>,
    facts: &AliasFacts,
    scoping: &Scoping,
    plan: &mut VariablePlan<'a>,
) {
    let mut noted: FxHashSet<SymbolId> = FxHashSet::default();
    let mut progressed = true;
    while progressed {
        progressed = false;
        for site in sites {
            let Some(name) = alias_target(site, targets, plan) else {
                continue;
            };
            if facts.lazy.blocked.contains(&site.symbol)
                || rejection(site, facts, scoping).is_some()
            {
                continue;
            }
            if plan.globally_reached.contains(&site.symbol) {
                if noted.insert(site.symbol) {
                    plan.rejected
                        .push((site.statement, notes::WRAPPER_ALIAS_GLOBAL_REACH));
                }
                continue;
            }
            plan.aliases.insert(site.symbol, name);
            plan.chosen
                .push((site.symbol, site.statement, site.expression));
            progressed = true;
        }
    }
}

fn refuse_globally_reached<'a>(
    program: &Program<'_>,
    cx: &Cx<'a, '_>,
    (objects, holders): (&[ObjectAlias], &[SymbolId]),
    targets: &mut FxHashMap<SymbolId, Ident<'a>>,
    plan: &mut VariablePlan<'a>,
) -> bool {
    let objects = objects
        .iter()
        .filter(|object| known_target(object.source, targets, plan).is_some())
        .map(|object| object.symbol);
    let mut bindings: Vec<SymbolId> = plan
        .chosen
        .iter()
        .map(|(symbol, _, _)| *symbol)
        .chain(objects)
        .collect();
    if !bindings.is_empty() {
        bindings.extend_from_slice(holders);
    }
    let wanted: Vec<SymbolId> = targets.keys().copied().collect();
    let Some(reached) = reached_roots(program, cx, &wanted, &bindings) else {
        return false;
    };
    targets.retain(|symbol, _| !reached.targets.contains(symbol));
    plan.aliases.clear();
    plan.chosen.clear();
    plan.globally_reached = reached.bindings;
    true
}

fn keeps_script_global_aliases(program: &Program<'_>, cx: &Cx<'_, '_>) -> bool {
    !cx.opts.nested_root
        && !cx.opts.unsafe_transforms
        && observers() != Observers::None
        && !program.source_type.is_module()
        && !has_module_syntax(program)
}

fn script_global_statements(
    sites: &[AliasSite],
    objects: &[ObjectAlias],
    scoping: &Scoping,
) -> FxHashSet<Span> {
    let root = scoping.root_scope_id();
    let at_root = |symbol: SymbolId| scoping.symbol_scope_id(symbol) == root;
    sites
        .iter()
        .filter(|site| at_root(site.symbol))
        .map(|site| site.statement)
        .chain(
            objects
                .iter()
                .filter(|object| at_root(object.symbol))
                .map(|object| object.statement),
        )
        .collect()
}

fn drop_unread_kept_aliases(program: &Program<'_>, plan: &mut VariablePlan<'_>, scoping: &Scoping) {
    let unread: FxHashSet<SymbolId> = plan
        .chosen
        .iter()
        .filter(|(symbol, statement, expression)| {
            plan.kept_statements.contains(statement)
                && scoping.get_resolved_reference_ids(*symbol).is_empty()
                && wrapped_init(program, (*statement, *expression)).is_none()
        })
        .map(|(symbol, _, _)| *symbol)
        .collect();
    if unread.is_empty() {
        return;
    }
    plan.chosen
        .retain(|(symbol, _, _)| !unread.contains(symbol));
    plan.aliases.retain(|symbol, _| !unread.contains(symbol));
}

fn wrapped_init(
    program: &Program<'_>,
    (statement, expression): (Span, Option<Span>),
) -> Option<Span> {
    if expression.is_some() {
        return None;
    }
    let Some(Statement::VariableDeclaration(declaration)) = statement_at(program, statement) else {
        return None;
    };
    let [declarator] = declaration.declarations.as_slice() else {
        return None;
    };
    let init = declarator.init.as_ref()?;
    (!matches!(init, Expression::Identifier(_))).then(|| init.span())
}

fn kept_init<'a>(
    program: &Program<'a>,
    plan: &VariablePlan<'a>,
    (symbol, statement, expression): (SymbolId, Span, Option<Span>),
) -> Option<(Span, Ident<'a>)> {
    let init = wrapped_init(program, (statement, expression))?;
    Some((init, *plan.aliases.get(&symbol)?))
}

fn kept_bindings<'a>(plan: &VariablePlan<'a>, cx: &Cx<'a, '_>) -> FxHashMap<SymbolId, Ident<'a>> {
    plan.chosen
        .iter()
        .filter(|(_, statement, _)| plan.kept_statements.contains(statement))
        .map(|(symbol, _, _)| {
            let name = cx.scoping().symbol_name(*symbol);
            (*symbol, Ident::from_str_in(name, cx))
        })
        .collect()
}

struct KeptBindings<'k, 'a> {
    names: &'k FxHashMap<SymbolId, Ident<'a>>,
}

impl<'a> VisitMut<'a> for KeptBindings<'_, 'a> {
    fn visit_binding_identifier(&mut self, it: &mut BindingIdentifier<'a>) {
        if let Some(name) = it
            .symbol_id
            .get()
            .and_then(|symbol| self.names.get(&symbol))
        {
            it.name = *name;
        }
    }
}

fn known_target<'a>(
    symbol: SymbolId,
    targets: &FxHashMap<SymbolId, Ident<'a>>,
    plan: &VariablePlan<'a>,
) -> Option<Ident<'a>> {
    targets
        .get(&symbol)
        .or_else(|| plan.aliases.get(&symbol))
        .copied()
}

fn object_rewrites<'a>(
    program: &Program<'_>,
    objects: &[ObjectAlias],
    targets: &FxHashMap<SymbolId, Ident<'a>>,
    facts: &AliasFacts,
    cx: &Cx<'a, '_>,
    plan: &mut VariablePlan<'a>,
) -> Vec<(Span, Vec<Span>, Ident<'a>)> {
    let scoping = cx.scoping();
    let checked = !cx.opts.rule_disabled(ALIAS_FORM_CHECKS);
    let mut candidates = Vec::new();
    for object in objects {
        let Some(name) = known_target(object.source, targets, plan) else {
            continue;
        };
        if plan.globally_reached.contains(&object.symbol) {
            plan.rejected
                .push((object.statement, notes::WRAPPER_ALIAS_GLOBAL_REACH));
            continue;
        }
        let site = AliasSite {
            symbol: object.symbol,
            source: object.source,
            statement: object.statement,
            expression: None,
        };
        match rejection(&site, facts, scoping).filter(|_| checked) {
            Some(reason) => plan.rejected.push((object.statement, reason)),
            None => candidates.push((object, name)),
        }
    }
    if candidates.is_empty() {
        return Vec::new();
    }
    if checked && !decoders_ignore_this(program, &plan.decoders) {
        for (object, _) in &candidates {
            plan.rejected
                .push((object.statement, notes::WRAPPER_OBJECT_ALIAS_THIS));
        }
        return Vec::new();
    }
    let wanted: FxHashMap<SymbolId, &str> = candidates
        .iter()
        .map(|(object, _)| (object.symbol, object.key.as_str()))
        .collect();
    let reads = member_reads(program, scoping, &wanted, checked);
    let mut rewrites = Vec::new();
    for (object, name) in candidates {
        match reads.get(&object.symbol) {
            Some(members) if checked && facts.lazy.blocks_members(object.source, members) => plan
                .rejected
                .push((object.statement, notes::WRAPPER_ALIAS_LAZY_DECODER)),
            Some(members) => rewrites.push((object.statement, members.clone(), name)),
            None => plan
                .rejected
                .push((object.statement, notes::WRAPPER_OBJECT_ALIAS_OTHER_USE)),
        }
    }
    rewrites
}

fn sequence_collapses<'a>(
    forms: &AliasForms,
    targets: &FxHashMap<SymbolId, Ident<'a>>,
    plan: &VariablePlan<'a>,
    scoping: &Scoping,
    checked: bool,
) -> Vec<(Span, Ident<'a>)> {
    if forms.sequences.is_empty() || (checked && has_with_statement(scoping)) {
        return Vec::new();
    }
    forms
        .sequences
        .iter()
        .filter(|(span, _)| !checked || !forms.deleted.contains(span))
        .filter_map(|(span, symbol)| Some((*span, known_target(*symbol, targets, plan)?)))
        .collect()
}

fn apply_alias_site<'a>(
    program: &Program<'a>,
    plan: &VariablePlan<'a>,
    site: (SymbolId, Span, Option<Span>),
    cx: &mut Cx<'a, '_>,
    edits: &mut ExprEdits<'a>,
    removals: &mut StmtEdits<'a>,
) {
    let (symbol, statement, expression) = site;
    let Some(expression) = expression else {
        removals.remove(statement);
        return;
    };
    if let Some(declaration) = plan.declarations.get(&symbol) {
        removals.remove(*declaration);
    }
    if is_bare_statement(program, statement, expression) {
        removals.remove(statement);
        return;
    }
    let Some(name) = decoder_name_at(program, expression, &*cx) else {
        cx.note(notes::WRAPPER_ALIAS_NOT_AN_IDENTIFIER, Some(expression));
        return;
    };
    if !edits.insert(
        expression,
        Expression::new_identifier(expression, name, &*cx),
    ) {
        cx.note(notes::WRAPPER_ALIAS_NO_SPAN, Some(expression));
    }
}

#[derive(Default)]
pub struct InlineDecoderWrappers {
    immediate_tried: bool,
    constants_tried: bool,
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(InlineDecoderWrappers::default())
}

impl<'a> Pass<'a> for InlineDecoderWrappers {
    fn name(&self) -> &'static str {
        "inline-decoder-wrappers"
    }

    fn watch(&self) -> Watch {
        skip_state::UNCHANGED_PROGRAM
    }

    fn replayed(&self, recorded: (&Carried, &Carried), now: &Carried) -> Option<Carried> {
        skip_state::replayed(recorded, now)
    }

    fn carried(&self) -> Carried {
        let own = [
            u64::from(self.immediate_tried),
            u64::from(self.constants_tried),
        ];
        skip_state::carried(&own, &[])
    }

    fn carry(&mut self, carried: &Carried) {
        if let [immediate, constants] = skip_state::carry(carried) {
            self.immediate_tried = *immediate == 1;
            self.constants_tried = *constants == 1;
        }
    }

    fn interest(&self) -> Interest {
        Interest::ENTER_PROGRAM
    }

    fn enter_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        if !self.constants_tried && crate::calls::take_constant_retry() {
            let constants = crate::wrapper_consts::inline_wrapper_constants(program, cx);
            self.constants_tried = constants == 0;
            if constants > 0 {
                cx.changed_by(constants);
                return;
            }
        }
        let shares = cx.opts.shares_init_order;
        let lifted = crate::string_array::legacy::lifted_any();
        if lifted {
            let immediate = inline_immediate_wrappers(program, cx);
            if immediate > 0 {
                cx.changed_by(immediate);
                return;
            }
        }
        let variable_changes = inline_variable_aliases(program, cx, shares, AliasTargets::Decoders);
        let mut rounds = inline_function_wrappers(program, cx);
        let mut changes = variable_changes + rounds.changes;
        if !rounds.kept.is_empty() {
            let kept = std::mem::take(&mut rounds.kept);
            let renamed =
                inline_variable_aliases(program, cx, false, AliasTargets::Wrappers(&kept));
            changes += renamed;
            if renamed > 0 {
                changes += inline_function_wrappers(program, cx).changes;
            }
        }
        if changes == 0 && !lifted && !self.immediate_tried && crate::calls::take_dynamic_seen() {
            let immediate = inline_immediate_wrappers(program, cx);
            self.immediate_tried = immediate == 0;
            changes += immediate;
        }
        cx.changed_by(changes);
    }
}

fn inline_variable_aliases<'a>(
    program: &mut Program<'a>,
    cx: &mut Cx<'a, '_>,
    shares: bool,
    wanted: AliasTargets<'_>,
) -> usize {
    let plan = variable_alias_plan(program, cx, shares, wanted);
    for (span, reason) in plan.rejected.iter().copied() {
        cx.note(reason, Some(span));
    }
    for (span, symbol) in plan.budget.iter().copied() {
        let name = cx.scoping().symbol_name(symbol).to_string();
        cx.note(notes::init_order_budget(&name), Some(span));
    }
    note_kept_self_assignments(program, &plan, cx);
    if plan.aliases.is_empty() && plan.objects.is_empty() && plan.collapses.is_empty() {
        return 0;
    }

    let mut renames = Renames::new();
    for (symbol, name) in &plan.aliases {
        renames.insert(*symbol, *name);
    }
    if renames.meets_an_unbound_reference(cx.scoping()) {
        return 0;
    }
    let kept = kept_bindings(&plan, cx);
    let mut renamed = renames.apply(program, cx.scoping(), &*cx);
    if !kept.is_empty() {
        KeptBindings { names: &kept }.visit_program(program);
    }

    let mut removals = StmtEdits::new();
    let mut edits = ExprEdits::new();
    for site in plan.chosen.iter().copied() {
        if !plan.kept_statements.contains(&site.1) {
            apply_alias_site(program, &plan, site, cx, &mut edits, &mut removals);
        } else if let Some((init, name)) = kept_init(program, &plan, site) {
            edits.insert(init, Expression::new_identifier(init, name, &*cx));
        }
    }
    for (statement, members, name) in &plan.objects {
        if !plan.kept_statements.contains(statement) {
            removals.remove(*statement);
        }
        for member in members {
            edits.insert(*member, Expression::new_identifier(*member, *name, &*cx));
        }
    }
    for (span, name) in plan.collapses.iter().copied() {
        edits.insert(span, Expression::new_identifier(span, name, &*cx));
    }
    for (statement, expression) in plan.self_assignments.iter().copied() {
        if is_bare_statement(program, statement, expression) {
            removals.remove(statement);
        }
    }
    renamed += edits.apply(program, cx.allocator(), cx.scoping_mut());
    renamed += removals.apply(program, cx.allocator(), cx.scoping_mut());
    renamed
}

struct SelfAssignments<'s> {
    scoping: &'s Scoping,
    decoders: &'s FxHashSet<SymbolId>,
    statement: Span,
    found: Vec<(Span, Span)>,
}

impl<'a> VisitJs<'a> for SelfAssignments<'_> {
    fn visit_statement(&mut self, it: &Statement<'a>) {
        let outer = std::mem::replace(&mut self.statement, it.span());
        walk_js::walk_statement(self, it);
        self.statement = outer;
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if it.operator == AssignmentOperator::Assign {
            if let AssignmentTarget::AssignmentTargetIdentifier(target) = &it.left {
                let written = resolved_symbol(target, self.scoping);
                if written.is_some_and(|symbol| self.decoders.contains(&symbol))
                    && written == reference_symbol(&it.right, self.scoping)
                {
                    self.found.push((self.statement, it.span));
                }
            }
        }
        walk_js::walk_assignment_expression(self, it);
    }
}

fn note_kept_self_assignments(program: &Program<'_>, plan: &VariablePlan<'_>, cx: &mut Cx<'_, '_>) {
    if plan.decoders.is_empty() {
        return;
    }
    let mut search = SelfAssignments {
        scoping: cx.scoping(),
        decoders: &plan.decoders,
        statement: Span::empty(0),
        found: Vec::new(),
    };
    search.visit_program(program);
    for (statement, expression) in search.found {
        if !is_bare_statement(program, statement, expression) {
            cx.note(notes::WRAPPER_ALIAS_SELF_ASSIGNMENT, Some(expression));
        }
    }
}

fn decoder_name_at<'a>(
    program: &Program<'_>,
    expression: Span,
    cx: &Cx<'a, '_>,
) -> Option<Ident<'a>> {
    let Expression::AssignmentExpression(assignment) = expression_at(program, expression)? else {
        return None;
    };
    Some(Ident::from_str_in(identifier_name(&assignment.right)?, cx))
}
