use oxc_allocator::GetAllocator;
use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::edit::{ExprEdits, StmtEdits};
use untwist_core::ast_util::inline::{inline_function_call, param_names, returned_expression};
use untwist_core::ast_util::literal::is_undefined_like;
use untwist_core::ast_util::matcher::{call_parts, var_function_or_declaration};
use untwist_core::ast_util::prop::identifier_name;
use untwist_core::pass::Cx;
use untwist_core::semantic::{
    block_function_symbols, is_constant_binding, is_hoisted_block_function, AnnexBWrites,
};

use crate::call_checks::{call_checks_apply, is_plain_function};
use crate::init_order::try_scan_init_order;
use crate::mutants::wrapper_guards_dropped;
use crate::notes;
use crate::primitive_names::{runs_in_the_declaring_function, PrimitiveNames};
use crate::probe::{expression_contains, holds_own_scope};
use crate::proof::refuse_annex_b_bindings;
use crate::proof::{kept_in_its_block, placed_in_its_block};
use crate::root_reach::{observed_roots, reached_roots};
use crate::stamp::{declaration_symbol, decoder_index, is_machinery_name};
use crate::units::MachineryDepth;
use crate::wrapper_args::{kinds_fit, SiteView};
use crate::wrapper_chain::{drop_broken_chains, promote_forwarders, Candidate, Chain, Fits};
use crate::wrapper_effects::{inline_keeping_effects, inline_local_writes};
use crate::wrapper_sites::{called_expression, collect_sites, CallSite, FunctionsAt, Sites};
use crate::wrapper_speculation;

pub const WRAPPER_ROUND_CAP: usize = 16;

pub const WRAPPER_EFFECT_CHECKS: &str = "inline-decoder-wrappers/effect-checks";

pub(crate) struct WrapperShape {
    pub(crate) statement: Span,
    pub(crate) symbol: SymbolId,
    pub(crate) function: Span,
    pub(crate) bound_by_var: bool,
    pub(crate) forwards_to: Option<SymbolId>,
}

pub(crate) fn uses_any_param(arguments: &AVec<'_, Argument<'_>>, names: &[&str]) -> bool {
    arguments.iter().any(|argument| {
        argument.as_expression().is_some_and(|expr| {
            expression_contains(expr, |inner| {
                identifier_name(inner).is_some_and(|name| names.contains(&name))
            })
        })
    })
}

fn wrapper_shape<'k, 'a>(
    stmt: &'k Statement<'a>,
    target: impl Fn(&IdentifierReference<'a>) -> Option<Option<SymbolId>>,
) -> Option<(WrapperShape, &'k Function<'a>)> {
    let declaration = var_function_or_declaration(stmt)?;
    if decoder_index(declaration.name).is_some() {
        return None;
    }
    let names = param_names(declaration.function)?;
    if names.is_empty() {
        return None;
    }
    let returned = returned_expression(declaration.function)?;
    let (callee, arguments) = call_parts(returned)?;
    if arguments.is_empty() {
        return None;
    }
    let Expression::Identifier(callee) = callee else {
        return None;
    };
    let forwards_to = target(callee)?;
    if !uses_any_param(arguments, &names) {
        return None;
    }
    let shape = WrapperShape {
        statement: stmt.span(),
        symbol: declaration_symbol(stmt)?,
        function: declaration.function.span,
        bound_by_var: matches!(stmt, Statement::VariableDeclaration(_)),
        forwards_to,
    };
    Some((shape, declaration.function))
}

pub(crate) fn returns_nested_function(function: &Function<'_>) -> bool {
    returned_expression(function)
        .is_some_and(|returned| expression_contains(returned, holds_own_scope))
}

pub(crate) fn is_substitutable_argument(expr: &Expression<'_>) -> bool {
    let inner = expr.without_parentheses();
    if is_undefined_like(inner) {
        return true;
    }
    match inner {
        Expression::Identifier(_)
        | Expression::NumericLiteral(_)
        | Expression::StringLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_) => true,
        Expression::UnaryExpression(unary) => {
            matches!(
                unary.operator,
                UnaryOperator::UnaryNegation
                    | UnaryOperator::UnaryPlus
                    | UnaryOperator::LogicalNot
                    | UnaryOperator::BitwiseNot
            ) && is_substitutable_argument(&unary.argument)
        }
        Expression::BinaryExpression(binary) => {
            is_substitutable_argument(&binary.left) && is_substitutable_argument(&binary.right)
        }
        other => called_expression(other).is_some_and(is_substitutable_decoder_call),
    }
}

fn is_substitutable_decoder_call(call: &CallExpression<'_>) -> bool {
    if identifier_name(&call.callee)
        .and_then(decoder_index)
        .is_none()
    {
        return false;
    }
    call.arguments.iter().all(|argument| {
        argument
            .as_expression()
            .is_some_and(is_substitutable_argument)
    })
}

pub(crate) fn arguments_are_substitutable(arguments: &AVec<'_, Argument<'_>>) -> bool {
    arguments.iter().all(|argument| {
        argument
            .as_expression()
            .is_some_and(is_substitutable_argument)
    })
}

struct BodyScan<'s> {
    scoping: &'s Scoping,
    params: FxHashSet<SymbolId>,
    forwards_to: Option<SymbolId>,
    forwards: usize,
    escapes: bool,
}

impl<'a> untwist_core::visit_js::VisitJs<'a> for BodyScan<'_> {
    untwist_core::hooks!(visit_identifier_reference, visit_expression);

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if is_machinery_name(it.name.as_str()) {
            return;
        }
        let symbol = it
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id());
        if symbol.is_some() && symbol == self.forwards_to {
            self.forwards += 1;
            return;
        }
        if !symbol.is_some_and(|symbol| self.params.contains(&symbol)) {
            self.escapes = true;
        }
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if matches!(
            it,
            Expression::ThisExpression(_) | Expression::NewTarget(_) | Expression::Super(_)
        ) {
            self.escapes = true;
            return;
        }
        untwist_core::visit_js::walk_js::walk_expression(self, it);
    }
}

pub(crate) fn body_is_self_contained(
    function: &Function<'_>,
    scoping: &Scoping,
    forwards_to: Option<SymbolId>,
) -> bool {
    let Some(returned) = returned_expression(function) else {
        return false;
    };
    let mut params = FxHashSet::default();
    for item in &function.params.items {
        let BindingPattern::BindingIdentifier(id) = &item.pattern else {
            return false;
        };
        let Some(symbol) = id.symbol_id.get() else {
            return false;
        };
        params.insert(symbol);
    }
    let mut scan = BodyScan {
        scoping,
        params,
        forwards_to,
        forwards: 0,
        escapes: false,
    };
    untwist_core::visit_js::VisitJs::visit_expression(&mut scan, returned);
    !scan.escapes && scan.forwards == usize::from(forwards_to.is_some())
}

fn hoisted_and_kept_in_its_block(scoping: &Scoping, symbol: SymbolId) -> bool {
    is_hoisted_block_function(scoping, symbol)
        && kept_in_its_block(scoping, &block_function_symbols(scoping), symbol)
}

pub(crate) fn binding_is_stable(scoping: &Scoping, symbol: SymbolId) -> bool {
    if wrapper_guards_dropped() {
        return true;
    }
    if !is_constant_binding(scoping, symbol) && !hoisted_and_kept_in_its_block(scoping, symbol) {
        return false;
    }
    let flags = scoping.scope_flags(scoping.symbol_scope_id(symbol));
    if flags.is_var() || flags.is_strict_mode() {
        return true;
    }
    let name = scoping.symbol_name(symbol);
    !scoping.root_unresolved_references().contains_key(name)
        && scoping
            .symbol_ids()
            .filter(|other| scoping.symbol_name(*other) == name)
            .count()
            == 1
}

pub(crate) fn arguments_hold_a_scope(arguments: &AVec<'_, Argument<'_>>) -> bool {
    arguments.iter().any(|argument| {
        argument
            .as_expression()
            .is_some_and(|expr| expression_contains(expr, holds_own_scope))
    })
}

const ALWAYS_DECLARED: [&str; 3] = ["undefined", "NaN", "Infinity"];

#[derive(Default)]
struct LexicalEnds {
    ends: FxHashMap<SymbolId, u32>,
    params: FxHashMap<SymbolId, Span>,
    end: u32,
}

impl<'a> VisitJs<'a> for LexicalEnds {
    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        if it.kind.is_lexical() {
            for declarator in &it.declarations {
                self.end = declarator.span.end;
                self.visit_binding_pattern(&declarator.id);
                self.end = 0;
            }
        }
        walk_js::walk_variable_declaration(self, it);
    }

    fn visit_formal_parameters(&mut self, it: &FormalParameters<'a>) {
        let patterns = it
            .items
            .iter()
            .map(|param| &param.pattern)
            .chain(it.rest.iter().map(|rest| &rest.rest.argument));
        for pattern in patterns {
            for id in pattern.get_binding_identifiers() {
                if let Some(symbol) = id.symbol_id.get() {
                    self.params.insert(symbol, it.span);
                }
            }
        }
        walk_js::walk_formal_parameters(self, it);
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        if let (Some(symbol), true) = (it.symbol_id.get(), self.end > 0) {
            self.ends.insert(symbol, self.end);
        }
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        if let (Some(symbol), true) = (
            it.id.as_ref().and_then(|id| id.symbol_id.get()),
            it.is_declaration(),
        ) {
            self.ends.insert(symbol, it.span.end);
        }
        walk_js::walk_class(self, it);
    }
}

fn lexical_ends(program: &Program<'_>) -> LexicalEnds {
    let mut ends = LexicalEnds::default();
    ends.visit_program(program);
    ends
}

struct Declared<'r> {
    scoping: &'r Scoping,
    lexical: &'r LexicalEnds,
    view: &'r SiteView<'r>,
}

impl Declared<'_> {
    fn may_be_in_its_dead_zone(&self, id: &IdentifierReference<'_>, symbol: SymbolId) -> bool {
        let scoping = self.scoping;
        if self
            .lexical
            .params
            .get(&symbol)
            .is_some_and(|params| params.start <= id.span.start && id.span.end <= params.end)
        {
            return true;
        }
        let flags = scoping.symbol_flags(symbol);
        let lexical = flags.intersects(SymbolFlags::BlockScopedVariable | SymbolFlags::Class)
            && !flags.intersects(SymbolFlags::Function | SymbolFlags::CatchVariable);
        if !lexical || self.view.holds_a_primitive(id) {
            return false;
        }
        let Some(reference) = id.reference_id.get() else {
            return true;
        };
        let after = self
            .lexical
            .ends
            .get(&symbol)
            .is_some_and(|end| *end <= id.span.start);
        !(after
            && runs_in_the_declaring_function(
                scoping,
                scoping.symbol_scope_id(symbol),
                scoping.get_reference(reference).scope_id(),
            ))
    }

    fn reads_an_undeclared_name(&self, expr: &Expression<'_>) -> bool {
        let scoping = self.scoping;
        let resolved = |id: &IdentifierReference<'_>| {
            id.reference_id
                .get()
                .and_then(|reference| scoping.get_reference(reference).symbol_id())
        };
        match expr.without_parentheses() {
            Expression::Identifier(id) => match resolved(id) {
                None => !ALWAYS_DECLARED.contains(&id.name.as_str()),
                Some(symbol) => self.may_be_in_its_dead_zone(id, symbol),
            },
            Expression::UnaryExpression(unary)
                if unary.operator == UnaryOperator::Typeof
                    && matches!(
                        unary.argument.without_parentheses(),
                        Expression::Identifier(id) if resolved(id).is_none()
                    ) =>
            {
                false
            }
            Expression::UnaryExpression(unary) => self.reads_an_undeclared_name(&unary.argument),
            Expression::BinaryExpression(binary) => {
                self.reads_an_undeclared_name(&binary.left)
                    || self.reads_an_undeclared_name(&binary.right)
            }
            Expression::CallExpression(call) => {
                self.reads_an_undeclared_name(&call.callee)
                    || call
                        .arguments
                        .iter()
                        .filter_map(Argument::as_expression)
                        .any(|argument| self.reads_an_undeclared_name(argument))
            }
            _ => false,
        }
    }

    fn any_argument(&self, arguments: &AVec<'_, Argument<'_>>) -> bool {
        arguments
            .iter()
            .filter_map(Argument::as_expression)
            .filter(|expression| is_substitutable_argument(expression))
            .any(|expression| self.reads_an_undeclared_name(expression))
    }
}

struct WrapperSearch<'p, 's> {
    scoping: &'s Scoping,
    units: MachineryDepth,
    checked: bool,
    speculating: bool,
    foreign_inside: bool,
    inside: FxHashSet<SymbolId>,
    found: Vec<WrapperShape>,
    forwarders: Vec<Candidate<'p>>,
    rejected: Vec<(Span, &'static str)>,
    unstable: Vec<WrapperShape>,
}

impl<'p> WrapperSearch<'p, '_> {
    fn target(&self, callee: &IdentifierReference<'_>) -> Option<Option<SymbolId>> {
        let name = callee.name.as_str();
        if decoder_index(name).is_some() {
            return Some(None);
        }
        if !self.checked || is_machinery_name(name) {
            return None;
        }
        let reference = callee.reference_id.get()?;
        self.scoping.get_reference(reference).symbol_id().map(Some)
    }

    fn forwards_to_foreign_decoder(&self, it: &Statement<'_>) -> bool {
        let Some(declaration) = var_function_or_declaration(it) else {
            return false;
        };
        let Some(Expression::CallExpression(call)) =
            returned_expression(declaration.function).map(Expression::without_parentheses)
        else {
            return false;
        };
        identifier_name(&call.callee).is_some_and(|name| self.units.foreign(name))
    }

    fn refusal(&self, shape: &WrapperShape, function: &Function<'_>) -> Option<&'static str> {
        if returns_nested_function(function) {
            return Some(notes::WRAPPER_NESTED_FUNCTION);
        }
        if !binding_is_stable(self.scoping, shape.symbol) {
            return Some(notes::WRAPPER_BINDING_UNSTABLE);
        }
        self.refusal_of_body(function)
    }

    fn refusal_of_body(&self, function: &Function<'_>) -> Option<&'static str> {
        if returns_nested_function(function) {
            return Some(notes::WRAPPER_NESTED_FUNCTION);
        }
        if !body_is_self_contained(function, self.scoping, None) {
            return Some(notes::WRAPPER_BODY_NOT_SELF_CONTAINED);
        }
        if self.checked && !is_plain_function(function) {
            return Some(notes::WRAPPER_SIGNATURE_NOT_PLAIN);
        }
        None
    }

    fn consider(&mut self, it: &Statement<'p>) {
        let statement: &'p Statement<'p> = self.alloc(it);
        let Some((shape, function)) = wrapper_shape(statement, |callee| self.target(callee)) else {
            return;
        };
        if shape.forwards_to.is_some() {
            self.forwarders.push(Candidate { shape, function });
            return;
        }
        match self.refusal(&shape, function) {
            Some(notes::WRAPPER_BINDING_UNSTABLE) if self.speculating => {
                match self.refusal_of_body(function) {
                    Some(reason) => self.rejected.push((shape.statement, reason)),
                    None => self.unstable.push(shape),
                }
            }
            Some(reason) => self.rejected.push((shape.statement, reason)),
            None => self.found.push(shape),
        }
    }
}

impl<'p> VisitJs<'p> for WrapperSearch<'p, '_> {
    fn visit_statement(&mut self, it: &Statement<'p>) {
        let entered = self.units.enter(it);
        if !self.units.inside() {
            self.consider(it);
        } else if self.foreign_inside && self.forwards_to_foreign_decoder(it) {
            self.inside.extend(declaration_symbol(it));
            self.consider(it);
        }
        walk_js::walk_statement(self, it);
        self.units.leave(entered);
    }
}

#[derive(Default)]
struct RoundPlan<'a> {
    edits: ExprEdits<'a>,
    removals: StmtEdits<'a>,
    notes: Vec<(String, Option<Span>)>,
    claimed: FxHashSet<usize>,
    blocked: FxHashSet<usize>,
    removed: FxHashSet<SymbolId>,
    kept: Vec<SymbolId>,
}

impl RoundPlan<'_> {
    fn defers(&self, id: usize, site: &CallSite<'_>, checked: bool) -> bool {
        (!checked && site.body_of.is_some())
            || self.blocked.contains(&id)
            || site
                .ancestors
                .iter()
                .any(|outer| self.claimed.contains(outer))
    }

    fn claim(&mut self, id: usize, site: &CallSite<'_>) {
        self.claimed.insert(id);
        self.blocked.insert(id);
        self.blocked.extend(site.ancestors.iter().copied());
    }

    fn keep(&mut self, span: Span, reason: &str) {
        self.notes.push((reason.to_string(), Some(span)));
    }
}

#[derive(Default)]
struct SiteCounts {
    rewritten: usize,
    deferred: usize,
}

enum Outcome {
    Rewritten,
    Deferred,
    Kept(String),
}

struct Wrapper<'r, 'p> {
    shape: &'r WrapperShape,
    function: &'r Function<'p>,
}

struct Round<'r, 'p, 'a, 'x> {
    sites: &'r Sites<'p>,
    chain: &'r Chain<'p>,
    view: SiteView<'r>,
    checked: bool,
    speculated: &'r FxHashMap<SymbolId, Vec<Span>>,
    lexical: &'r LexicalEnds,
    declared_view: SiteView<'r>,
    cx: &'r Cx<'a, 'x>,
}

type Attempt<'a> = (Option<Expression<'a>>, fn() -> String);

fn site_kept() -> String {
    notes::WRAPPER_SITE_KEPT.to_string()
}

impl<'p, 'a> Round<'_, 'p, 'a, '_> {
    fn plain(&self, wrapper: &Wrapper<'_, 'p>, site: &CallSite<'p>) -> Attempt<'a> {
        if !self.checked {
            let inlined = inline_function_call(wrapper.function, site.arguments, self.cx);
            return (inlined, site_kept);
        }
        let fits: Fits<'_> = &kinds_fit;
        let inlined = self.chain.inline_through(
            (site.wrapper, site.arguments, site.in_parameters),
            &self.view,
            fits,
            self.cx,
        );
        (inlined, notes::wrapper_site_impure_argument)
    }

    fn keeping_effects(&self, wrapper: &Wrapper<'_, 'p>, site: &CallSite<'p>) -> Attempt<'a> {
        let effect_checks = !self.cx.opts.rule_disabled(WRAPPER_EFFECT_CHECKS);
        let inlined = if self.checked && effect_checks {
            inline_local_writes(
                self.chain,
                &self.view,
                site.wrapper,
                site.arguments,
                site.span,
                self.cx,
            )
        } else if self.checked && wrapper.shape.forwards_to.is_some() {
            None
        } else {
            let function = wrapper.function;
            inline_keeping_effects(function, site.arguments, site.span, effect_checks, self.cx)
        };
        (inlined, notes::wrapper_site_impure_argument)
    }

    fn rewrite_site(
        &self,
        wrapper: &Wrapper<'_, 'p>,
        id: usize,
        site: &CallSite<'p>,
        plan: &mut RoundPlan<'a>,
    ) -> Outcome {
        let body_is_gone = site
            .body_of
            .is_some_and(|body| plan.removed.contains(&body));
        if self.checked && body_is_gone {
            return Outcome::Rewritten;
        }
        if plan.defers(id, site, self.checked) {
            return Outcome::Deferred;
        }
        if arguments_hold_a_scope(site.arguments) {
            return Outcome::Kept(notes::wrapper_site_scoped_argument());
        }
        let unsafe_lane = self.cx.opts.unsafe_transforms;
        let declared = Declared {
            scoping: self.cx.scoping(),
            lexical: self.lexical,
            view: &self.declared_view,
        };
        if unsafe_lane && declared.any_argument(site.arguments) {
            return Outcome::Kept(notes::wrapper_site_undeclared_argument());
        }
        let (inlined, refusal) = if arguments_are_substitutable(site.arguments) {
            self.plain(wrapper, site)
        } else if self.sites.holds_another_site(id) {
            return Outcome::Deferred;
        } else {
            self.keeping_effects(wrapper, site)
        };
        if inlined.is_some_and(|inlined| plan.edits.insert(site.span, inlined)) {
            plan.claim(id, site);
            return Outcome::Rewritten;
        }
        Outcome::Kept(refusal())
    }

    fn rewrite_sites(&self, wrapper: &Wrapper<'_, 'p>, plan: &mut RoundPlan<'a>) -> SiteCounts {
        let mut counts = SiteCounts::default();
        for id in self.sites.of(wrapper.shape.symbol).iter().copied() {
            let Some(site) = self.sites.all.get(id) else {
                continue;
            };
            match self.rewrite_site(wrapper, id, site, plan) {
                Outcome::Rewritten => counts.rewritten += 1,
                Outcome::Deferred => {
                    counts.deferred += 1;
                    plan.keep(site.span, notes::WRAPPER_SITE_KEPT);
                }
                Outcome::Kept(reason) => plan.keep(site.span, &reason),
            }
        }
        counts
    }

    fn rewrite_wrapper(
        &self,
        functions: &FunctionsAt<'p>,
        shape: &WrapperShape,
        plan: &mut RoundPlan<'a>,
        poisoned: &mut FxHashSet<SymbolId>,
    ) {
        let Some(function) = functions.get(shape.function) else {
            plan.notes.push((
                notes::WRAPPER_BODY_MISSING.to_string(),
                Some(shape.function),
            ));
            return;
        };
        let counts = self.rewrite_sites(&Wrapper { shape, function }, plan);
        if counts.deferred > 0 {
            poisoned.insert(shape.symbol);
        }
        let references = self
            .cx
            .scoping()
            .get_resolved_reference_ids(shape.symbol)
            .len();
        let speculated = self.speculated.get(&shape.symbol).map_or(0, Vec::len);
        let proven = references.saturating_sub(speculated);
        settle_wrapper(shape, counts.rewritten, proven, plan, poisoned);
    }
}

fn settle_wrapper(
    shape: &WrapperShape,
    rewritten: usize,
    references: usize,
    plan: &mut RoundPlan<'_>,
    poisoned: &FxHashSet<SymbolId>,
) {
    if poisoned.contains(&shape.symbol) {
        plan.notes
            .push((notes::WRAPPER_DEFERRED.to_string(), Some(shape.statement)));
        return;
    }
    if rewritten == references {
        if plan.removals.remove(shape.statement) {
            plan.removed.insert(shape.symbol);
        }
        return;
    }
    plan.kept.push(shape.symbol);
    plan.notes.push((
        notes::wrapper_partial(rewritten, references),
        Some(shape.statement),
    ));
}

type Rejected = Vec<(Span, &'static str)>;

fn refuse_var_wrappers_read_early(
    program: &Program<'_>,
    scoping: &Scoping,
    found: &mut Vec<WrapperShape>,
    rejected: &mut Rejected,
) {
    if wrapper_guards_dropped() || !found.iter().any(|shape| shape.bound_by_var) {
        return;
    }
    let order = try_scan_init_order(program, scoping);
    let ignored = FxHashSet::default();
    let (kept, early): (Vec<WrapperShape>, Vec<WrapperShape>) =
        std::mem::take(found).into_iter().partition(|shape| {
            !shape.bound_by_var
                || order.as_ref().is_some_and(|order| {
                    order.declaration_slot(shape.statement).is_some_and(|slot| {
                        order.symbol_is_initialised_before_use(slot, shape.symbol, &ignored)
                    })
                })
        });
    *found = kept;
    rejected.extend(
        early
            .into_iter()
            .map(|shape| (shape.statement, notes::WRAPPER_READ_BEFORE_DECLARATION)),
    );
}

fn refuse_annex_b_wrappers(
    (program, scoping): (&Program<'_>, &Scoping),
    admitted: &FxHashMap<SymbolId, Vec<Span>>,
    found: &mut Vec<WrapperShape>,
    rejected: &mut Rejected,
) {
    if found.is_empty() || wrapper_guards_dropped() || crate::mutants::annex_b_writes_trusted() {
        return;
    }
    let writes = AnnexBWrites::of(program, scoping);
    if writes.is_empty() {
        return;
    }
    let functions = block_function_symbols(scoping);
    let (written, kept): (Vec<_>, Vec<_>) = std::mem::take(found).into_iter().partition(|shape| {
        let speculated = admitted.contains_key(&shape.symbol);
        writes.may_write(shape.symbol)
            && !is_own_block_function(&writes, &functions, scoping, (shape.symbol, speculated))
    });
    *found = kept;
    rejected.extend(
        written
            .into_iter()
            .map(|shape| (shape.statement, notes::WRAPPER_BINDING_UNSTABLE)),
    );
}

fn is_own_block_function(
    writes: &AnnexBWrites,
    functions: &FxHashSet<SymbolId>,
    scoping: &Scoping,
    (symbol, speculated): (SymbolId, bool),
) -> bool {
    let kept = match speculated {
        true => placed_in_its_block,
        false => kept_in_its_block,
    };
    writes
        .functions()
        .iter()
        .find(|function| function.function == symbol)
        .is_some_and(|function| {
            function.target.is_none_or(|target| target == symbol)
                && kept(scoping, functions, symbol)
        })
}

fn refuse_globally_reached_wrappers(
    program: &Program<'_>,
    cx: &Cx<'_, '_>,
    found: &mut Vec<WrapperShape>,
    rejected: &mut Rejected,
) {
    let symbols: Vec<SymbolId> = found.iter().map(|shape| shape.symbol).collect();
    let Some(reached) = observed_roots(program, cx, &symbols)
        .or_else(|| reached_roots(program, cx, &[], &symbols).map(|reached| reached.bindings))
    else {
        return;
    };
    let (refused, kept): (Vec<_>, Vec<_>) = std::mem::take(found)
        .into_iter()
        .partition(|shape| reached.contains(&shape.symbol));
    *found = kept;
    rejected.extend(
        refused
            .into_iter()
            .map(|shape| (shape.statement, notes::WRAPPER_GLOBAL_REACH)),
    );
}

struct FoundWrappers {
    found: Vec<WrapperShape>,
    rejected: Rejected,
    inside: FxHashSet<SymbolId>,
    speculated: FxHashMap<SymbolId, Vec<Span>>,
}

fn find_wrappers(program: &Program<'_>, cx: &mut Cx<'_, '_>) -> Option<FoundWrappers> {
    let checked = call_checks_apply(cx.opts);
    let mut search = WrapperSearch {
        scoping: cx.scoping(),
        units: if cx.opts.unsafe_transforms {
            MachineryDepth::owned_by(crate::bridge::decoder_units(
                program,
                cx.scoping(),
                crate::stamp::is_unedited(cx),
            ))
        } else {
            MachineryDepth::every_unit()
        },
        checked,
        speculating: cx.opts.unsafe_transforms && crate::legacy_reach::speculates_escapes(),
        foreign_inside: cx.opts.unsafe_transforms,
        inside: FxHashSet::default(),
        found: Vec::new(),
        forwarders: Vec::new(),
        rejected: Vec::new(),
        unstable: Vec::new(),
    };
    search.visit_program(program);
    let WrapperSearch {
        mut found,
        forwarders,
        mut rejected,
        unstable,
        inside,
        speculating,
        ..
    } = search;
    let admitted =
        wrapper_speculation::admit(program, cx.scoping(), unstable, (&mut found, &mut rejected));
    if found.is_empty() && rejected.is_empty() {
        return None;
    }
    promote_forwarders(forwarders, &mut found, cx.scoping());
    refuse_annex_b_wrappers(
        (program, cx.scoping()),
        &admitted,
        &mut found,
        &mut rejected,
    );
    refuse_var_wrappers_read_early(program, cx.scoping(), &mut found, &mut rejected);
    refuse_globally_reached_wrappers(program, cx, &mut found, &mut rejected);
    if checked {
        let site = |shape: &WrapperShape| (shape.statement, [shape.symbol]);
        refuse_annex_b_bindings(&mut found, site, program, cx);
        drop_broken_chains(&mut found);
    }
    let speculated =
        wrapper_speculation::defer((program, cx.scoping()), &found, &admitted, speculating);
    Some(FoundWrappers {
        found,
        rejected,
        inside,
        speculated,
    })
}

fn plan_round<'p, 'a>(
    program: &Program<'p>,
    cx: &mut Cx<'a, '_>,
    poisoned: &mut FxHashSet<SymbolId>,
) -> Option<RoundPlan<'a>> {
    let FoundWrappers {
        found,
        rejected,
        inside,
        speculated,
    } = find_wrappers(program, cx)?;
    let cx = &*cx;
    let checked = call_checks_apply(cx.opts);
    let sites = collect_sites(program, cx.scoping(), &found, &inside);
    let primitives = if checked {
        PrimitiveNames::collect(program, cx.scoping())
    } else {
        PrimitiveNames::default()
    };
    let functions = FunctionsAt::search(program, &found);
    let mut chain = Chain::default();
    for shape in found.iter().filter(|_| checked) {
        if let Some(function) = functions.get(shape.function) {
            chain.add(shape, function);
        }
    }
    let (lexical, unsafe_primitives) = match cx.opts.unsafe_transforms {
        true => (
            lexical_ends(program),
            PrimitiveNames::collect(program, cx.scoping()),
        ),
        false => (LexicalEnds::default(), PrimitiveNames::default()),
    };
    let round = Round {
        sites: &sites,
        chain: &chain,
        view: SiteView::new(cx.scoping(), &primitives),
        checked,
        speculated: &speculated,
        lexical: &lexical,
        declared_view: SiteView::new(cx.scoping(), &unsafe_primitives),
        cx,
    };
    let mut plan = RoundPlan {
        notes: rejected
            .iter()
            .map(|(span, reason)| (reason.to_string(), Some(*span)))
            .collect(),
        ..RoundPlan::default()
    };
    let forwarders = found
        .iter()
        .rev()
        .filter(|shape| shape.forwards_to.is_some());
    let bases = found.iter().filter(|shape| shape.forwards_to.is_none());
    for shape in forwarders.chain(bases) {
        round.rewrite_wrapper(&functions, shape, &mut plan, poisoned);
    }
    Some(plan)
}

pub struct WrapperRounds {
    pub changes: usize,
    pub kept: Vec<SymbolId>,
}

pub fn inline_function_wrappers<'a>(
    program: &mut Program<'a>,
    cx: &mut Cx<'a, '_>,
) -> WrapperRounds {
    let mut rounds = WrapperRounds {
        changes: 0,
        kept: Vec::new(),
    };
    let mut poisoned: FxHashSet<SymbolId> = FxHashSet::default();
    for round in 0..WRAPPER_ROUND_CAP {
        let Some(plan) = plan_round(program, cx, &mut poisoned) else {
            return rounds;
        };
        let RoundPlan {
            edits,
            removals,
            notes,
            kept,
            ..
        } = plan;
        for (message, span) in notes {
            cx.note(message, span);
        }
        rounds.kept = kept;
        let applied = edits.apply(program, cx.allocator(), cx.scoping_mut())
            + removals.apply(program, cx.allocator(), cx.scoping_mut());
        rounds.changes += applied;
        if applied == 0 {
            return rounds;
        }
        if round + 1 == WRAPPER_ROUND_CAP {
            cx.note(notes::wrapper_rounds(WRAPPER_ROUND_CAP), None);
        }
    }
    rounds
}
