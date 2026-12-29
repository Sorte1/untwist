use std::ops::Range;

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::visit_js::{walk_js, VisitJs};

use super::source_facts::{holder_of, Facts, HashCall, Holder};
use super::source_index::{Chains, Starts};
use super::source_locks::{
    is_member_named, named_member, symbol_of, texts_read, CODE_UNIT_READS, MAX_ROUNDS,
};

const WIDE_SEARCH: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Place(usize);

impl Place {
    fn symbol(symbol: SymbolId) -> Self {
        Self(symbol.index() * 2)
    }

    fn key(index: usize) -> Self {
        Self(index * 2 + 1)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Origin {
    pub(super) target: SymbolId,
    pub(super) reader: Option<Span>,
    hashed: bool,
}

struct Value {
    places: Range<usize>,
    origins: Range<usize>,
    hashes: bool,
}

struct Hold {
    place: Place,
    value: Value,
}

struct Comparison {
    test: Span,
    value: Value,
    needs_stored: Vec<SymbolId>,
}

type Held = Vec<Option<Box<FxHashSet<Origin>>>>;

pub(super) struct Flow<'f, 's, 'a> {
    facts: &'f Facts<'s, 'a>,
    calls: FxHashMap<Span, Vec<HashCall>>,
    keys: FxHashMap<&'a str, usize>,
    places: Vec<Place>,
    origins: Vec<Origin>,
    holds: Vec<Hold>,
    literals: Vec<(SymbolId, Vec<SymbolId>)>,
    comparisons: Vec<Comparison>,
}

fn stored_when(expr: &Expression<'_>, scoping: &Scoping, needed: &mut Vec<SymbolId>) -> Option<()> {
    match expr.without_parentheses() {
        Expression::NumericLiteral(_)
        | Expression::StringLiteral(_)
        | Expression::BigIntLiteral(_) => Some(()),
        Expression::UnaryExpression(unary) => stored_when(&unary.argument, scoping, needed),
        Expression::BinaryExpression(binary) => {
            stored_when(&binary.left, scoping, needed)?;
            stored_when(&binary.right, scoping, needed)
        }
        Expression::CallExpression(call) => match call.callee.without_parentheses() {
            Expression::StaticMemberExpression(m) if !m.optional => {
                stored_when(&m.object, scoping, needed)
            }
            Expression::ComputedMemberExpression(m) if !m.optional => {
                stored_when(&m.object, scoping, needed)
            }
            _ => None,
        },
        other => {
            needed.push(symbol_of(other, scoping)?);
            Some(())
        }
    }
}

fn needs_stored(expr: &Expression<'_>, scoping: &Scoping) -> Option<Vec<SymbolId>> {
    let mut needed = Vec::new();
    stored_when(expr, scoping, &mut needed)?;
    Some(needed)
}

struct Mentions<'m, 'f, 's, 'a> {
    flow: &'m mut Flow<'f, 's, 'a>,
    hashes: bool,
}

impl<'a> VisitJs<'a> for Mentions<'_, '_, '_, 'a> {
    untwist_core::hooks!(
        visit_function,
        visit_arrow_function_expression,
        visit_expression
    );

    fn visit_function(&mut self, _it: &Function<'a>, _flags: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _it: &ArrowFunctionExpression<'a>) {}

    fn visit_expression(&mut self, it: &Expression<'a>) {
        let facts = self.flow.facts;
        texts_read(it, facts.scoping, |target| {
            if facts.bound.contains_key(&target) {
                self.flow.origins.push(Origin {
                    target,
                    reader: None,
                    hashed: false,
                });
            }
        });
        match it {
            Expression::Identifier(_) => {
                let place = symbol_of(it, facts.scoping).map(Place::symbol);
                self.flow.places.extend(place);
            }
            Expression::StaticMemberExpression(_) | Expression::ComputedMemberExpression(_) => {
                self.hashes |= is_member_named(it, &CODE_UNIT_READS);
                if let Some((_, key)) = named_member(it) {
                    let place = self.flow.key(key);
                    self.flow.places.push(place);
                }
            }
            Expression::CallExpression(call) => {
                self.hashes |= symbol_of(&call.callee, facts.scoping)
                    .is_some_and(|callee| facts.hashing(callee));
                let found = self.flow.calls.get(&call.span).into_iter().flatten();
                self.flow.origins.extend(found.map(|found| Origin {
                    target: found.target,
                    reader: Some(found.reader),
                    hashed: true,
                }));
            }
            _ => {}
        }
        walk_js::walk_expression(self, it);
    }
}

fn joined(held: &Held, places: &[Place], origins: &[Origin], hashes: bool) -> FxHashSet<Origin> {
    let from_places = places
        .iter()
        .filter_map(|place| held[place.0].as_deref())
        .flatten();
    from_places
        .chain(origins)
        .map(|origin| Origin {
            hashed: origin.hashed || hashes,
            ..*origin
        })
        .collect()
}

impl<'f, 's, 'a> Flow<'f, 's, 'a> {
    pub(super) fn new(facts: &'f Facts<'s, 'a>) -> Self {
        let mut calls: FxHashMap<Span, Vec<HashCall>> = FxHashMap::default();
        for call in &facts.hash_calls {
            calls.entry(call.span).or_default().push(*call);
        }
        Self {
            facts,
            calls,
            keys: FxHashMap::default(),
            places: Vec::new(),
            origins: Vec::new(),
            holds: Vec::new(),
            literals: Vec::new(),
            comparisons: Vec::new(),
        }
    }

    fn key(&mut self, name: &'a str) -> Place {
        let next = self.keys.len();
        Place::key(*self.keys.entry(name).or_insert(next))
    }

    fn value(&mut self, expr: &Expression<'a>) -> Value {
        let (places, origins) = (self.places.len(), self.origins.len());
        let mut mentions = Mentions {
            flow: self,
            hashes: false,
        };
        mentions.visit_expression(expr);
        let hashes = mentions.hashes;
        Value {
            places: places..self.places.len(),
            origins: origins..self.origins.len(),
            hashes,
        }
    }

    fn hold(&mut self, place: Place, expr: &Expression<'a>) {
        let value = self.value(expr);
        if !(value.places.is_empty() && value.origins.is_empty()) {
            self.holds.push(Hold { place, value });
        }
    }

    fn compare(&mut self, test: Span, (value, stored): (&Expression<'a>, &Expression<'a>)) {
        let Some(needs_stored) = needs_stored(stored, self.facts.scoping) else {
            return;
        };
        let value = self.value(value);
        self.comparisons.push(Comparison {
            test,
            value,
            needs_stored,
        });
    }

    fn place_of(&mut self, holder: Holder<'a>) -> Place {
        match holder {
            Holder::Symbol(symbol) => Place::symbol(symbol),
            Holder::Key(name) => self.key(name),
        }
    }

    fn origins_of(&self, held: &Held, value: &Value) -> FxHashSet<Origin> {
        joined(
            held,
            &self.places[value.places.clone()],
            &self.origins[value.origins.clone()],
            value.hashes,
        )
    }

    fn places_len(&self) -> usize {
        self.facts.scoping.symbols_len().max(self.keys.len()) * 2
    }

    #[inline(never)]
    fn held(&self) -> Held {
        let mut held: Held = vec![None; self.places_len()];
        for _ in 0..MAX_ROUNDS {
            let mut changed = false;
            for hold in &self.holds {
                let origins = self.origins_of(&held, &hold.value);
                if !origins.is_empty() {
                    let at = held[hold.place.0].get_or_insert_default();
                    let before = at.len();
                    at.extend(origins);
                    changed |= at.len() != before;
                }
            }
            if !changed {
                break;
            }
        }
        held
    }

    #[inline(never)]
    fn stored(&self) -> FxHashSet<SymbolId> {
        let mut stored = FxHashSet::default();
        for _ in 0..MAX_ROUNDS {
            let before = stored.len();
            for (symbol, needed) in &self.literals {
                if needed.iter().all(|symbol| stored.contains(symbol)) {
                    stored.insert(*symbol);
                }
            }
            if stored.len() == before {
                break;
            }
        }
        stored
    }

    pub(super) fn tests(&self) -> FxHashSet<(Span, Origin)> {
        if self.origins.is_empty() {
            return FxHashSet::default();
        }
        let held = self.held();
        let stored = self.stored();
        self.comparisons
            .iter()
            .filter(|comparison| comparison.needs_stored.iter().all(|s| stored.contains(s)))
            .flat_map(|comparison| {
                self.origins_of(&held, &comparison.value)
                    .into_iter()
                    .filter(|origin| origin.hashed)
                    .map(|origin| (comparison.test, origin))
            })
            .collect()
    }
}

impl<'a> VisitJs<'a> for Flow<'_, '_, 'a> {
    untwist_core::hooks!(
        visit_variable_declarator,
        visit_assignment_expression,
        visit_binary_expression,
        visit_switch_statement
    );

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) {
            if let Some(symbol) = id.symbol_id.get() {
                let needed = needs_stored(init, self.facts.scoping);
                self.literals.extend(needed.map(|needed| (symbol, needed)));
                self.hold(Place::symbol(symbol), init);
            }
        }
        walk_js::walk_variable_declarator(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if let Some(holder) = holder_of(&it.left, self.facts.scoping) {
            let place = self.place_of(holder);
            self.hold(place, &it.right);
        }
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_binary_expression(&mut self, it: &BinaryExpression<'a>) {
        if it.operator.is_equality() {
            self.compare(it.span, (&it.left, &it.right));
            self.compare(it.span, (&it.right, &it.left));
        }
        walk_js::walk_binary_expression(self, it);
    }

    fn visit_switch_statement(&mut self, it: &SwitchStatement<'a>) {
        for test in it.cases.iter().filter_map(|case| case.test.as_ref()) {
            self.compare(test.span(), (&it.discriminant, test));
            self.compare(test.span(), (test, &it.discriminant));
        }
        walk_js::walk_switch_statement(self, it);
    }
}

struct Near<'m, 'f, 's, 'a> {
    flow: &'m mut Flow<'f, 's, 'a>,
    wanted: FxHashSet<Span>,
    starts: Starts,
}

impl<'a> VisitJs<'a> for Near<'_, '_, '_, 'a> {
    untwist_core::hooks!(visit_statement, visit_expression);

    fn visit_statement(&mut self, it: &Statement<'a>) {
        if self.starts.any_within(it.span()) {
            walk_js::walk_statement(self, it);
        }
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if !self.starts.any_within(it.span()) {
            return;
        }
        if self.wanted.contains(&it.span()) {
            self.flow.value(it);
        }
        walk_js::walk_expression(self, it);
    }
}

#[inline(never)]
fn values_by_place(flow: &mut Flow<'_, '_, '_>) -> Chains {
    let facts = flow.facts;
    let places: Vec<Option<usize>> = facts
        .values
        .iter()
        .map(|value| value.holder.map(|holder| flow.place_of(holder).0))
        .collect();
    Chains::of(flow.places_len(), places.into_iter())
}

#[inline(never)]
pub(super) fn a_hash_reaches_a_text<'a>(program: &Program<'a>, facts: &Facts<'_, 'a>) -> bool {
    let mut hashes = facts.hash_starts();
    let mut wanted: FxHashSet<Span> = facts
        .values
        .iter()
        .map(|value| value.span)
        .filter(|span| hashes.any_within(*span))
        .collect();
    let mut flow = Flow::new(facts);
    let by_place = values_by_place(&mut flow);
    let mut seen: FxHashSet<Span> = FxHashSet::default();
    let mut followed: FxHashSet<Place> = FxHashSet::default();
    while !wanted.is_empty() {
        seen.extend(&wanted);
        if seen.len() * WIDE_SEARCH > facts.values.len() {
            return true;
        }
        let starts = Starts::of(wanted.iter().map(|span| span.start));
        flow.places.clear();
        let mut near = Near {
            flow: &mut flow,
            wanted,
            starts,
        };
        near.visit_program(program);
        if !flow.origins.is_empty() {
            return true;
        }
        wanted = flow
            .places
            .iter()
            .filter(|place| followed.insert(**place))
            .flat_map(|place| by_place.at(place.0))
            .map(|index| facts.values[index].span)
            .filter(|span| !seen.contains(span))
            .collect();
    }
    false
}
