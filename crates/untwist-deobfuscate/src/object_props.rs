use crate::skip_state;
use oxc_allocator::{CloneIn, GetAllocator};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::edit::StmtEdits;
use untwist_core::ast_util::prop::{literal_member_parts, prop_name};
use untwist_core::ast_util::readonly::{is_readonly_object, readonly_uses, ObjectUses, PropRead};
use untwist_core::ast_util::respan::fresh_spans_expression;
use untwist_core::pass::{Carried, Cx, ExpressionKind, ExpressionVariants, Interest, Pass, Watch};
use untwist_core::printed_slot::{prints, quoted_reads};
use untwist_core::semantic::scope_hazard;

use crate::bindings::unexposed_globals;
use crate::init_order::{
    lend_order_and_uses, pass_done, reads_are_initialised, refuse_read_before_declaration,
    InitOrder, LentOrder,
};
use crate::notes;
use untwist_core::semantic::pins::keeps_script_top_level;

use called::{AliasRead, Forgiven};
pub(crate) use guess::mark_uncertain_uses;

mod called;
mod guess;
mod keyed;
mod spans;
mod writes;

pub const PASS: &str = "inline-object-props";

pub const KEYED_RULE: &str = "inline-object-props/keyed";

const PROTO_KEY: &str = "__proto__";

pub fn ambiguous_key(expr: &Expression<'_>) -> Option<String> {
    let Expression::ObjectExpression(object) = expr else {
        return None;
    };
    let mut seen: FxHashSet<String> = FxHashSet::default();
    for property in &object.properties {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            continue;
        };
        let Some(name) = prop_name(&property.key) else {
            continue;
        };
        let name = name.into_owned();
        if name == PROTO_KEY || !seen.insert(name.clone()) {
            return Some(name);
        }
    }
    None
}

fn is_word_key(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

pub fn literal_props<'k, 'a>(
    expr: &'k Expression<'a>,
) -> Option<Vec<(String, &'k Expression<'a>)>> {
    let Expression::ObjectExpression(object) = expr else {
        return None;
    };
    let mut props: Vec<(String, &'k Expression<'a>)> = Vec::with_capacity(object.properties.len());
    for property in &object.properties {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return None;
        };
        if property.method || property.kind != PropertyKind::Init {
            return None;
        }
        let name = prop_name(&property.key)?;
        if !is_word_key(&name) || name == PROTO_KEY {
            return None;
        }
        if !matches!(
            property.value,
            Expression::StringLiteral(_) | Expression::NumericLiteral(_)
        ) {
            return None;
        }
        set_last(&mut props, name.into_owned(), &property.value);
    }
    if props.is_empty() {
        return None;
    }
    Some(props)
}

fn set_last<T>(props: &mut Vec<(String, T)>, name: String, value: T) {
    match props.iter_mut().find(|(known, _)| *known == name) {
        Some((_, held)) => *held = value,
        None => props.push((name, value)),
    }
}

struct Declared {
    statement: Span,
    symbol: SymbolId,
    value_spans: Vec<(String, Span)>,
}

#[derive(Default)]
struct Search {
    found: Vec<Declared>,
    refused: Vec<(Span, String)>,
}

fn declared_initialiser<'k, 'a>(stmt: &'k Statement<'a>) -> Option<&'k Expression<'a>> {
    let Statement::VariableDeclaration(declaration) = stmt else {
        return None;
    };
    declaration.declarations.first()?.init.as_ref()
}

impl<'a> VisitJs<'a> for Search {
    fn visit_statement(&mut self, it: &Statement<'a>) {
        if let Some(declared) = declared_object(it) {
            self.found.push(declared);
        } else if let Some(name) = declared_initialiser(it).and_then(ambiguous_key) {
            self.refused.push((it.span(), name));
        }
        walk_js::walk_statement(self, it);
    }
}

fn declared_object(stmt: &Statement<'_>) -> Option<Declared> {
    let Statement::VariableDeclaration(declaration) = stmt else {
        return None;
    };
    if declaration.declarations.len() != 1 {
        return None;
    }
    let declarator = declaration.declarations.first()?;
    let BindingPattern::BindingIdentifier(id) = &declarator.id else {
        return None;
    };
    let props = literal_props(declarator.init.as_ref()?)?;
    Some(Declared {
        statement: stmt.span(),
        symbol: id.symbol_id.get()?,
        value_spans: props
            .into_iter()
            .map(|(name, value)| (name, value.span()))
            .collect(),
    })
}

fn undefined_property<'u>(candidate: &Declared, reads: &'u [PropRead]) -> Option<&'u PropRead> {
    reads.iter().find(|read| {
        !candidate
            .value_spans
            .iter()
            .any(|(name, _)| *name == read.name)
    })
}

fn value_span(candidate: &Declared, name: &str) -> Option<Span> {
    candidate
        .value_spans
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, span)| *span)
}

type Values<'p> = FxHashMap<Span, &'p Expression<'p>>;

fn text_reads<'r>(
    values: &'r Values<'_>,
    admitted: &'r [(&'r Declared, Reads<'r>)],
) -> impl Iterator<Item = (Span, bool)> + 'r {
    admitted.iter().flat_map(move |(candidate, reads)| {
        reads.reads.iter().filter_map(move |read| {
            let value = values.get(&value_span(candidate, &read.name)?)?;
            Some((
                read.member_span,
                matches!(value, Expression::StringLiteral(_)),
            ))
        })
    })
}

fn substitute_reads<'a>(
    (values, quoted): (&Values<'_>, &FxHashSet<Span>),
    candidate: &Declared,
    reads: &[PropRead],
    cx: &mut Cx<'a, '_>,
    edits: &mut spans::Edits<'a>,
) -> usize {
    let mut substituted = 0usize;
    for read in reads {
        if quoted.contains(&read.member_span) {
            continue;
        }
        let value = value_span(candidate, &read.name).and_then(|span| values.get(&span));
        let Some(value) = value else {
            cx.note(
                notes::object_prop_value_missing(&read.name),
                Some(read.member_span),
            );
            continue;
        };
        if edits.insert(read.member_span, value.clone_in(cx.allocator())) {
            substituted += 1;
        }
    }
    substituted
}

struct Reads<'r> {
    reads: &'r [PropRead],
    unknown: u32,
}

fn admits(
    candidate: &Declared,
    reads: &[PropRead],
    order: &InitOrder,
    cx: &mut Cx<'_, '_>,
) -> bool {
    if let Some(read) = undefined_property(candidate, reads) {
        cx.note(
            notes::object_missing_prop(&read.name),
            Some(read.member_span),
        );
        return false;
    }
    if let Err(refused) = reads_are_initialised(reads, candidate.statement, order) {
        refuse_read_before_declaration(
            refused,
            candidate.symbol,
            candidate.statement,
            notes::OBJECT_READ_BEFORE_DECLARATION,
            cx,
        );
        return false;
    }
    true
}

fn inline_declared_object<'a>(
    (values, quoted): (&Values<'_>, &FxHashSet<Span>),
    (candidate, kept): (&Declared, bool),
    Reads { reads, unknown }: Reads<'_>,
    cx: &mut Cx<'a, '_>,
    edits: &mut spans::Edits<'a>,
    removals: &mut StmtEdits<'a>,
) {
    let substituted = substitute_reads((values, quoted), candidate, reads, cx, edits);
    if substituted == reads.len() {
        if unknown == 0 && !kept {
            removals.remove(candidate.statement);
        }
        return;
    }
    if reads.iter().any(|read| quoted.contains(&read.member_span)) {
        return;
    }
    cx.note(
        notes::object_props_partial(substituted, reads.len()),
        Some(candidate.statement),
    );
}

type UsesBySymbol = FxHashMap<SymbolId, ObjectUses>;

#[cfg(debug_assertions)]
fn record_strict(order: &InitOrder, uses: &UsesBySymbol) {
    let strict: UsesBySymbol = uses
        .iter()
        .filter(|(_, uses)| is_readonly_object(uses))
        .map(|(symbol, uses)| (*symbol, uses.clone()))
        .collect();
    crate::fused::check::record_order_and_uses("object-props", order, &strict);
}

#[derive(Clone, Copy)]
struct Wants {
    keyed: bool,
    called_aliases: bool,
}

fn order_and_uses(
    program: &Program<'_>,
    cx: &mut Cx<'_, '_>,
    candidates: &[Declared],
    wants: Wants,
) -> (LentOrder, UsesBySymbol, Forgiven) {
    let symbols: FxHashSet<SymbolId> = candidates.iter().map(|declared| declared.symbol).collect();
    let shares = cx.opts.shares_init_order;
    let (order, mut uses) = lend_order_and_uses(shares, program, cx, &symbols);
    let aliased = match wants.called_aliases {
        true => called::forgive_called_aliases(program, cx.scoping(), candidates, &mut uses.uses),
        false => Forgiven::default(),
    };
    let mut uses = readonly_uses(uses);
    #[cfg(debug_assertions)]
    record_strict(&order, &uses);
    if uses.values().all(is_readonly_object) {
        return (order, uses, aliased);
    }
    if wants.keyed {
        keyed::resolve_keyed(
            program,
            cx.scoping(),
            &mut uses,
            &order,
            cx.opts.unsafe_transforms,
        );
    } else {
        uses.retain(|_, uses| is_readonly_object(uses));
    }
    uses.shrink_to_fit();
    (order, uses, aliased)
}

fn add_alias_reads(
    mut aliases: Vec<AliasRead>,
    (candidates, uses): (&mut Vec<Declared>, &mut UsesBySymbol),
    order: &InitOrder,
    program: &Program<'_>,
    cx: &mut Cx<'_, '_>,
) {
    if aliases.is_empty() {
        return;
    }
    aliases.retain(|alias| alias.is_set_after_its_object(order));
    crate::proof::refuse_annex_b_bindings(
        &mut aliases,
        |alias| {
            (
                alias.declared.statement,
                [alias.declared.symbol, alias.object.0],
            )
        },
        program,
        cx,
    );
    for alias in aliases {
        uses.insert(alias.declared.symbol, alias.uses);
        candidates.push(alias.declared);
    }
}

fn candidate_reads(uses: &ObjectUses) -> Reads<'_> {
    let unknown = if is_readonly_object(uses) {
        0
    } else {
        uses.keyed
    };
    Reads {
        reads: &uses.reads,
        unknown,
    }
}

fn unreferenced_statements(
    candidates: &[Declared],
    keeps_root: bool,
    scoping: &oxc_semantic::Scoping,
) -> Vec<Span> {
    candidates
        .iter()
        .filter(|declared| {
            let root = scoping.symbol_scope_id(declared.symbol) == scoping.root_scope_id();
            !(keeps_root && root)
                && scoping
                    .get_resolved_reference_ids(declared.symbol)
                    .is_empty()
                && scoping.symbol_redeclarations(declared.symbol).is_empty()
        })
        .map(|declared| declared.statement)
        .collect()
}

#[derive(Default)]
pub struct InlineObjectProps {
    superset_only: bool,
    called_aliases: bool,
}

pub fn boxed_past_called_aliases<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(InlineObjectProps {
        called_aliases: true,
        ..InlineObjectProps::default()
    })
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(InlineObjectProps::default())
}

pub fn boxed_superset<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(InlineObjectProps {
        superset_only: true,
        ..InlineObjectProps::default()
    })
}

const ACTED_ON_EXPRESSIONS: ExpressionVariants = ExpressionVariants::of(&[
    ExpressionKind::StaticMemberExpression,
    ExpressionKind::ComputedMemberExpression,
]);

impl<'a> Pass<'a> for InlineObjectProps {
    fn name(&self) -> &'static str {
        PASS
    }

    fn watch(&self) -> Watch {
        skip_state::UNCHANGED_PROGRAM
    }

    fn replayed(&self, recorded: (&Carried, &Carried), now: &Carried) -> Option<Carried> {
        skip_state::replayed(recorded, now)
    }

    fn carried(&self) -> Carried {
        skip_state::carried(
            &[],
            &[u64::from(self.superset_only) | u64::from(self.called_aliases) << 1],
        )
    }

    fn carry(&mut self, carried: &Carried) {
        skip_state::carry(carried);
    }

    fn interest(&self) -> Interest {
        (Interest::ENTER_PROGRAM | Interest::EXIT_EXPRESSION).on_expressions(ACTED_ON_EXPRESSIONS)
    }

    fn requires_extended(&self) -> bool {
        self.superset_only
    }

    fn enter_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        if scope_hazard(cx.scoping()).is_some() {
            return;
        }
        let search = {
            let mut search = Search::default();
            search.visit_program(program);
            search
        };
        for (span, name) in &search.refused {
            cx.note(notes::object_ambiguous_key(name), Some(*span));
        }
        let mut candidates = unexposed_globals(
            search.found,
            |declared| declared.symbol,
            program,
            cx.scoping(),
        );
        if candidates.is_empty() {
            return;
        }
        let shares = cx.opts.shares_init_order;
        let wants = Wants {
            keyed: self.superset_only && !cx.opts.rule_disabled(KEYED_RULE),
            called_aliases: self.called_aliases,
        };
        let (order, mut uses, forgiven) = order_and_uses(program, cx, &candidates, wants);
        let keeps_root = keeps_script_top_level(program, cx.opts);
        let unreferenced = unreferenced_statements(&candidates, keeps_root, cx.scoping());
        candidates.retain(|declared| uses.contains_key(&declared.symbol));
        crate::proof::refuse_annex_b_bindings(
            &mut candidates,
            |declared| (declared.statement, [declared.symbol]),
            program,
            cx,
        );
        let kept_objects = forgiven.kept;
        add_alias_reads(
            forgiven.aliases,
            (&mut candidates, &mut uses),
            &order,
            program,
            cx,
        );
        let mut admitted = Vec::new();
        for candidate in &candidates {
            let Some(reads) = uses.get(&candidate.symbol).map(candidate_reads) else {
                continue;
            };
            if admits(candidate, reads.reads, &order, cx) {
                admitted.push((candidate, reads));
            }
        }
        let values = spans::expressions_at(
            program,
            admitted.iter().flat_map(|(candidate, reads)| {
                reads
                    .reads
                    .iter()
                    .filter_map(|read| value_span(candidate, &read.name))
            }),
        );
        let texts = text_reads(&values, &admitted).collect();
        let quoted = quoted_reads(program, cx.scoping(), texts);
        let mut edits = spans::Edits::default();
        let mut removals = StmtEdits::new();
        for statement in unreferenced {
            removals.remove(statement);
        }
        for (candidate, reads) in admitted {
            let scoping = cx.scoping();
            let is_root = scoping.symbol_scope_id(candidate.symbol) == scoping.root_scope_id();
            let kept = keeps_root && is_root || kept_objects.contains(&candidate.symbol);
            let candidate = (candidate, kept);
            inline_declared_object(
                (&values, &quoted),
                candidate,
                reads,
                cx,
                &mut edits,
                &mut removals,
            );
        }
        if !self.superset_only {
            order.give_back_any(program, cx);
        }
        let wanted = edits.len() + removals.len();
        let applied = edits.apply(program, cx.allocator())
            + removals.apply(program, cx.allocator(), cx.scoping_mut());
        cx.changed_by(applied);
        pass_done(shares, applied > 0);
        if applied != wanted {
            cx.note(
                notes::planned_and_applied_edits(PASS, wanted, applied),
                None,
            );
        }
    }

    fn exit_expression(&mut self, expr: &mut Expression<'a>, cx: &mut Cx<'a, '_>) {
        let mut replacement = {
            let Some((object, name)) = literal_member_parts(expr) else {
                return;
            };
            let Some(props) = literal_props(object) else {
                if let Some(duplicate) = ambiguous_key(object) {
                    cx.note(notes::object_ambiguous_key(&duplicate), Some(object.span()));
                }
                return;
            };
            let Some((_, value)) = props.into_iter().find(|(key, _)| *key == name) else {
                return;
            };
            value.clone_in(cx.allocator())
        };
        if prints(cx.tcx, expr, cx.opts.unsafe_transforms) {
            return;
        }
        if !fresh_spans_expression(&mut replacement) {
            cx.note(notes::OBJECT_PROPS_SPANS_EXHAUSTED, Some(expr.span()));
            return;
        }
        *expr = replacement;
        cx.changed();
        pass_done(cx.opts.shares_init_order, true);
    }
}
