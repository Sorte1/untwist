use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::BinaryOperator;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::visit_js::{walk_js, VisitJs};

use super::ast::{member, Key};

const CODE_UNIT_READS: [&str; 2] = ["charCodeAt", "codePointAt"];
const MAX_ROUNDS: usize = 16;

pub(super) struct SourceLock {
    pub(super) test: Span,
    pub(super) checked: Span,
    pub(super) reader: Option<Span>,
}

struct FunctionFact {
    span: Span,
    parent: Option<usize>,
    hashes: bool,
}

struct CallFact {
    span: Span,
    owner: Option<usize>,
    callee: SymbolId,
    arguments: Vec<(usize, SymbolId)>,
}

struct Facts<'s> {
    scoping: &'s Scoping,
    functions: Vec<FunctionFact>,
    open: Vec<usize>,
    bound: FxHashMap<SymbolId, Vec<usize>>,
    params: FxHashMap<SymbolId, (usize, usize)>,
    read: FxHashSet<SymbolId>,
    calls: Vec<CallFact>,
}

fn symbol_of(expr: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    super::ast::Ctx { scoping }.symbol(expr)
}

fn argument(call: &[Argument<'_>], scoping: &Scoping) -> Option<SymbolId> {
    symbol_of(call.first()?.as_expression()?, scoping)
}

fn is_member_named(expr: &Expression<'_>, names: &[&str]) -> bool {
    matches!(member(expr), Some((_, Key::Str(key))) if names.contains(&key.as_str()))
}

fn is_free(expr: &Expression<'_>, name: &str, scoping: &Scoping) -> bool {
    matches!(expr.without_parentheses(), Expression::Identifier(id) if id.name == name)
        && symbol_of(expr, scoping).is_none()
}

fn is_text(expr: &Expression<'_>) -> bool {
    matches!(
        expr.without_parentheses(),
        Expression::StringLiteral(_) | Expression::TemplateLiteral(_)
    )
}

fn texts_read(expr: &Expression<'_>, scoping: &Scoping) -> Vec<SymbolId> {
    match expr {
        Expression::CallExpression(call) => match member(&call.callee) {
            Some((object, Key::Str(key))) if key == "toString" && call.arguments.is_empty() => {
                symbol_of(object, scoping).into_iter().collect()
            }
            Some((object, Key::Str(key)))
                if (key == "call" || key == "apply")
                    && (is_member_named(object, &["toString"])
                        || is_free(object, "toString", scoping)) =>
            {
                argument(&call.arguments, scoping).into_iter().collect()
            }
            None if is_free(&call.callee, "String", scoping) => {
                argument(&call.arguments, scoping).into_iter().collect()
            }
            _ => Vec::new(),
        },
        Expression::NewExpression(call) if is_free(&call.callee, "String", scoping) => {
            argument(&call.arguments, scoping).into_iter().collect()
        }
        Expression::BinaryExpression(sum) if sum.operator == BinaryOperator::Addition => {
            match (is_text(&sum.left), is_text(&sum.right)) {
                (true, _) => symbol_of(&sum.right, scoping).into_iter().collect(),
                (_, true) => symbol_of(&sum.left, scoping).into_iter().collect(),
                _ => Vec::new(),
            }
        }
        Expression::TemplateLiteral(template) => template
            .expressions
            .iter()
            .filter_map(|part| symbol_of(part, scoping))
            .collect(),
        _ => Vec::new(),
    }
}

fn function_span(expr: &Expression<'_>) -> Option<Span> {
    match expr.without_parentheses() {
        Expression::FunctionExpression(function) => Some(function.span),
        Expression::ArrowFunctionExpression(arrow) => Some(arrow.span),
        _ => None,
    }
}

fn argument_symbols(arguments: &[Argument<'_>], scoping: &Scoping) -> Vec<(usize, SymbolId)> {
    arguments
        .iter()
        .take_while(|argument| !matches!(argument, Argument::SpreadElement(_)))
        .enumerate()
        .filter_map(|(at, argument)| Some((at, symbol_of(argument.as_expression()?, scoping)?)))
        .collect()
}

impl<'s> Facts<'s> {
    fn of(program: &Program<'_>, scoping: &'s Scoping) -> Self {
        let mut facts = Self {
            scoping,
            functions: Vec::new(),
            open: Vec::new(),
            bound: FxHashMap::default(),
            params: FxHashMap::default(),
            read: FxHashSet::default(),
            calls: Vec::new(),
        };
        let mut named = Vec::new();
        FactScan {
            facts: &mut facts,
            named: &mut named,
        }
        .visit_program(program);
        let at: FxHashMap<Span, usize> = facts
            .functions
            .iter()
            .enumerate()
            .map(|(index, function)| (function.span, index))
            .collect();
        for (symbol, span) in named {
            if let Some(index) = at.get(&span) {
                facts.bound.entry(symbol).or_default().push(*index);
            }
        }
        facts.spread_hashing();
        facts.spread_reads();
        facts
    }

    fn enter(&mut self, span: Span, params: &FormalParameters<'_>) {
        let index = self.functions.len();
        for (position, param) in params.items.iter().enumerate() {
            if let BindingPattern::BindingIdentifier(id) = &param.pattern {
                if let Some(symbol) = id.symbol_id.get() {
                    self.params.insert(symbol, (index, position));
                }
            }
        }
        self.functions.push(FunctionFact {
            span,
            parent: self.open.last().copied(),
            hashes: false,
        });
        self.open.push(index);
    }

    fn mark_hashing(&mut self, from: Option<usize>) -> bool {
        let mut at = from;
        let mut changed = false;
        while let Some(index) = at.filter(|index| !self.functions[*index].hashes) {
            self.functions[index].hashes = true;
            changed = true;
            at = self.functions[index].parent;
        }
        changed
    }

    fn hashing(&self, symbol: SymbolId) -> bool {
        self.bound
            .get(&symbol)
            .is_some_and(|bound| bound.iter().any(|index| self.functions[*index].hashes))
    }

    fn spread_hashing(&mut self) {
        for _ in 0..MAX_ROUNDS {
            let owners: Vec<usize> = self
                .calls
                .iter()
                .filter(|call| self.hashing(call.callee))
                .filter_map(|call| call.owner)
                .collect();
            let changed = owners.into_iter().fold(false, |changed, owner| {
                self.mark_hashing(Some(owner)) || changed
            });
            if !changed {
                return;
            }
        }
    }

    fn reads_argument(&self, callee: SymbolId, position: usize) -> Option<usize> {
        let bound = self.bound.get(&callee)?;
        self.read.iter().find_map(|symbol| {
            let (function, at) = self.params.get(symbol)?;
            (*at == position && bound.contains(function)).then_some(*function)
        })
    }

    fn spread_reads(&mut self) {
        self.read
            .retain(|symbol| self.params.contains_key(symbol) || self.bound.contains_key(symbol));
        for _ in 0..MAX_ROUNDS {
            let known: FxHashSet<(usize, usize)> = self
                .read
                .iter()
                .filter_map(|symbol| self.params.get(symbol).copied())
                .collect();
            let passed: Vec<SymbolId> = self
                .calls
                .iter()
                .filter_map(|call| Some((call, self.bound.get(&call.callee)?)))
                .flat_map(|(call, bound)| {
                    call.arguments
                        .iter()
                        .filter(|(at, symbol)| {
                            self.params.contains_key(symbol)
                                && bound
                                    .iter()
                                    .any(|function| known.contains(&(*function, *at)))
                        })
                        .map(|(_, symbol)| *symbol)
                })
                .collect();
            let before = self.read.len();
            self.read.extend(passed);
            if self.read.len() == before {
                return;
            }
        }
    }

    fn hash_calls(&self) -> Vec<HashCall> {
        self.calls
            .iter()
            .filter(|call| self.hashing(call.callee))
            .flat_map(|call| {
                call.arguments.iter().filter_map(|(at, target)| {
                    self.bound.get(target)?;
                    let reader = self.reads_argument(call.callee, *at)?;
                    Some(HashCall {
                        span: call.span,
                        target: *target,
                        reader: self.functions[reader].span,
                    })
                })
            })
            .collect()
    }

    fn reads_a_function(&self) -> bool {
        self.read
            .iter()
            .any(|symbol| self.bound.contains_key(symbol))
    }
}

struct FactScan<'f, 's> {
    facts: &'f mut Facts<'s>,
    named: &'f mut Vec<(SymbolId, Span)>,
}

impl<'a> VisitJs<'a> for FactScan<'_, '_> {
    untwist_core::hooks!(
        visit_function,
        visit_arrow_function_expression,
        visit_variable_declarator,
        visit_expression
    );

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        if let Some(symbol) = it.id.as_ref().and_then(|id| id.symbol_id.get()) {
            self.named.push((symbol, it.span));
        }
        self.facts.enter(it.span, &it.params);
        walk_js::walk_function(self, it, flags);
        self.facts.open.pop();
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.facts.enter(it.span, &it.params);
        walk_js::walk_arrow_function_expression(self, it);
        self.facts.open.pop();
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(span)) =
            (&it.id, it.init.as_ref().and_then(function_span))
        {
            self.named
                .extend(id.symbol_id.get().map(|symbol| (symbol, span)));
        }
        walk_js::walk_variable_declarator(self, it);
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        let scoping = self.facts.scoping;
        match it {
            Expression::StaticMemberExpression(_) | Expression::ComputedMemberExpression(_)
                if is_member_named(it, &CODE_UNIT_READS) =>
            {
                let owner = self.facts.open.last().copied();
                self.facts.mark_hashing(owner);
            }
            Expression::AssignmentExpression(assign) => {
                if let (AssignmentTarget::AssignmentTargetIdentifier(id), Some(span)) =
                    (&assign.left, function_span(&assign.right))
                {
                    let symbol = id
                        .reference_id
                        .get()
                        .and_then(|id| scoping.get_reference(id).symbol_id());
                    self.named.extend(symbol.map(|symbol| (symbol, span)));
                }
            }
            Expression::CallExpression(call) => {
                if let Some(callee) = symbol_of(&call.callee, scoping) {
                    self.facts.calls.push(CallFact {
                        span: call.span,
                        owner: self.facts.open.last().copied(),
                        callee,
                        arguments: argument_symbols(&call.arguments, scoping),
                    });
                }
            }
            _ => {}
        }
        self.facts.read.extend(texts_read(it, scoping));
        walk_js::walk_expression(self, it);
    }
}

#[derive(Clone, Copy)]
struct HashCall {
    span: Span,
    target: SymbolId,
    reader: Span,
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Place {
    Symbol(SymbolId),
    Key(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Origin {
    target: SymbolId,
    reader: Option<Span>,
    hashed: bool,
}

struct Flow<'f, 's> {
    facts: &'f Facts<'s>,
    calls: FxHashMap<Span, Vec<HashCall>>,
    held: FxHashMap<Place, FxHashSet<Origin>>,
    stored: FxHashSet<SymbolId>,
    tests: FxHashSet<(Span, Origin)>,
    changed: bool,
}

struct Mentions<'m, 'f, 's> {
    flow: &'m Flow<'f, 's>,
    origins: FxHashSet<Origin>,
    hashes: bool,
}

impl Mentions<'_, '_, '_> {
    fn add_place(&mut self, place: &Place) {
        if let Some(held) = self.flow.held.get(place) {
            self.origins.extend(held.iter().copied());
        }
    }
}

impl<'a> VisitJs<'a> for Mentions<'_, '_, '_> {
    untwist_core::hooks!(
        visit_function,
        visit_arrow_function_expression,
        visit_expression
    );

    fn visit_function(&mut self, _it: &Function<'a>, _flags: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _it: &ArrowFunctionExpression<'a>) {}

    fn visit_expression(&mut self, it: &Expression<'a>) {
        let facts = self.flow.facts;
        for target in texts_read(it, facts.scoping) {
            if facts.bound.contains_key(&target) {
                self.origins.insert(Origin {
                    target,
                    reader: None,
                    hashed: false,
                });
            }
        }
        match it {
            Expression::Identifier(_) => {
                if let Some(symbol) = symbol_of(it, facts.scoping) {
                    self.add_place(&Place::Symbol(symbol));
                }
            }
            Expression::StaticMemberExpression(_) | Expression::ComputedMemberExpression(_) => {
                self.hashes |= is_member_named(it, &CODE_UNIT_READS);
                if let Some((_, Key::Str(key))) = member(it) {
                    self.add_place(&Place::Key(key));
                }
            }
            Expression::CallExpression(call) => {
                self.hashes |= symbol_of(&call.callee, facts.scoping)
                    .is_some_and(|callee| facts.hashing(callee));
                for found in self.flow.calls.get(&call.span).into_iter().flatten() {
                    self.origins.insert(Origin {
                        target: found.target,
                        reader: Some(found.reader),
                        hashed: true,
                    });
                }
            }
            _ => {}
        }
        walk_js::walk_expression(self, it);
    }
}

impl Flow<'_, '_> {
    fn origins(&self, expr: &Expression<'_>) -> FxHashSet<Origin> {
        let mut mentions = Mentions {
            flow: self,
            origins: FxHashSet::default(),
            hashes: false,
        };
        mentions.visit_expression(expr);
        let hashes = mentions.hashes;
        mentions
            .origins
            .into_iter()
            .map(|origin| Origin {
                hashed: origin.hashed || hashes,
                ..origin
            })
            .collect()
    }

    fn hold(&mut self, place: Place, value: &Expression<'_>) {
        let origins = self.origins(value);
        if !origins.is_empty() {
            let held = self.held.entry(place).or_default();
            let before = held.len();
            held.extend(origins);
            self.changed |= held.len() != before;
        }
    }

    fn is_stored(&self, expr: &Expression<'_>) -> bool {
        match expr.without_parentheses() {
            Expression::NumericLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::BigIntLiteral(_) => true,
            Expression::UnaryExpression(unary) => self.is_stored(&unary.argument),
            Expression::BinaryExpression(binary) => {
                self.is_stored(&binary.left) && self.is_stored(&binary.right)
            }
            Expression::CallExpression(call) => {
                member(&call.callee).is_some_and(|(object, _)| self.is_stored(object))
            }
            other => symbol_of(other, self.facts.scoping)
                .is_some_and(|symbol| self.stored.contains(&symbol)),
        }
    }

    fn compare(&mut self, test: Span, (value, stored): (&Expression<'_>, &Expression<'_>)) {
        if self.is_stored(stored) {
            let hashed = self.origins(value).into_iter().filter(|o| o.hashed);
            self.tests.extend(hashed.map(|origin| (test, origin)));
        }
    }
}

fn place_of(target: &AssignmentTarget<'_>, scoping: &Scoping) -> Option<Place> {
    match target {
        AssignmentTarget::AssignmentTargetIdentifier(id) => scoping
            .get_reference(id.reference_id.get()?)
            .symbol_id()
            .map(Place::Symbol),
        AssignmentTarget::StaticMemberExpression(member) => {
            Some(Place::Key(member.property.name.to_string()))
        }
        AssignmentTarget::ComputedMemberExpression(member) => {
            super::ast::string(&member.expression).map(Place::Key)
        }
        _ => None,
    }
}

impl<'a> VisitJs<'a> for Flow<'_, '_> {
    untwist_core::hooks!(
        visit_variable_declarator,
        visit_assignment_expression,
        visit_binary_expression,
        visit_switch_statement
    );

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) {
            if let Some(symbol) = id.symbol_id.get() {
                if self.is_stored(init) {
                    self.changed |= self.stored.insert(symbol);
                }
                self.hold(Place::Symbol(symbol), init);
            }
        }
        walk_js::walk_variable_declarator(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if let Some(place) = place_of(&it.left, self.facts.scoping) {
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

fn mentions_hashing(source: &str) -> bool {
    CODE_UNIT_READS
        .iter()
        .any(|name| untwist_core::text::contains(source, name))
}

pub(super) fn source_locks(program: &Program<'_>, scoping: &Scoping) -> Vec<SourceLock> {
    if !mentions_hashing(program.source_text) {
        return Vec::new();
    }
    let facts = Facts::of(program, scoping);
    let found = facts.hash_calls();
    if found.is_empty() && !facts.reads_a_function() {
        return Vec::new();
    }
    let mut calls: FxHashMap<Span, Vec<HashCall>> = FxHashMap::default();
    for call in found {
        calls.entry(call.span).or_default().push(call);
    }
    let mut flow = Flow {
        facts: &facts,
        calls,
        held: FxHashMap::default(),
        stored: FxHashSet::default(),
        tests: FxHashSet::default(),
        changed: true,
    };
    let mut rounds = 0;
    while flow.changed && rounds < MAX_ROUNDS {
        flow.changed = false;
        rounds += 1;
        flow.visit_program(program);
    }
    let mut locks: Vec<SourceLock> = flow
        .tests
        .iter()
        .flat_map(|(test, origin)| {
            facts.bound[&origin.target].iter().map(|index| SourceLock {
                test: *test,
                checked: facts.functions[*index].span,
                reader: origin.reader,
            })
        })
        .collect();
    locks.sort_unstable_by_key(|lock| (lock.test.start, lock.checked.start));
    locks
}
