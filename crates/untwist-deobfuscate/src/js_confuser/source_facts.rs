use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use super::integrity_guard::{guard, Guard};
use super::source_index::{Chains, Starts};
use super::source_locks::{
    symbol_of, text_key, text_read_by_call, text_read_by_hidden_key, text_read_by_new,
    text_read_by_sum, texts_read_by_template, StoredHash, CODE_UNIT_READS, MAX_ROUNDS,
};

struct FunctionFact {
    span: Span,
    names: Vec<SymbolId>,
    parent: Option<usize>,
    hashes: bool,
}

struct CallFact {
    span: Span,
    callee: SymbolId,
    arguments: Vec<(usize, SymbolId)>,
}

struct CallSite {
    callee: SymbolId,
    owner: Option<usize>,
    start: u32,
}

#[derive(Clone, Copy)]
pub(super) enum Holder<'a> {
    Symbol(SymbolId),
    Key(&'a str),
}

pub(super) struct ValueFact<'a> {
    pub(super) span: Span,
    pub(super) holder: Option<Holder<'a>>,
}

#[derive(Clone, Copy)]
pub(super) struct HashCall {
    pub(super) span: Span,
    pub(super) target: SymbolId,
    pub(super) reader: Span,
}

pub(super) struct Facts<'s, 'a> {
    pub(super) scoping: &'s Scoping,
    functions: Vec<FunctionFact>,
    open: Vec<usize>,
    naming: Option<(SymbolId, Span)>,
    newly_hashing: Vec<usize>,
    pub(super) bound: FxHashMap<SymbolId, Vec<usize>>,
    is_bound: Vec<bool>,
    params: Vec<Option<(usize, usize)>>,
    texts_read: Vec<SymbolId>,
    hidden_reads: Vec<SymbolId>,
    calls: Vec<CallFact>,
    sites: Vec<CallSite>,
    code_unit_reads: Vec<u32>,
    guards: Vec<Guard>,
    pub(super) values: Vec<ValueFact<'a>>,
    pub(super) hash_calls: Vec<HashCall>,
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

pub(super) fn holder_of<'a>(
    target: &AssignmentTarget<'a>,
    scoping: &Scoping,
) -> Option<Holder<'a>> {
    match target {
        AssignmentTarget::AssignmentTargetIdentifier(id) => scoping
            .get_reference(id.reference_id.get()?)
            .symbol_id()
            .map(Holder::Symbol),
        AssignmentTarget::StaticMemberExpression(member) => {
            Some(Holder::Key(member.property.name.as_str()))
        }
        AssignmentTarget::ComputedMemberExpression(member) => {
            text_key(&member.expression).map(Holder::Key)
        }
        _ => None,
    }
}

impl<'s, 'a> Facts<'s, 'a> {
    pub(super) fn of(program: &Program<'a>, scoping: &'s Scoping) -> Self {
        let mut facts = Self {
            scoping,
            functions: Vec::new(),
            open: Vec::new(),
            naming: None,
            newly_hashing: Vec::new(),
            bound: FxHashMap::default(),
            is_bound: vec![false; scoping.symbols_len()],
            params: vec![None; scoping.symbols_len()],
            texts_read: Vec::new(),
            hidden_reads: Vec::new(),
            calls: Vec::new(),
            sites: Vec::new(),
            code_unit_reads: Vec::new(),
            guards: Vec::new(),
            values: Vec::new(),
            hash_calls: Vec::new(),
        };
        FactScan { facts: &mut facts }.visit_program(program);
        facts
    }

    pub(super) fn stored_hashes(&self, source: &str) -> Vec<StoredHash> {
        self.guards
            .iter()
            .filter_map(|guard| {
                let bound = self.bound.get(&guard.target)?;
                let mut spans = bound.iter().map(|index| self.function_at(*index));
                let checked = spans.find(|span| guard.passes(source, *span))?;
                Some(StoredHash {
                    test: guard.test,
                    checked,
                })
            })
            .collect()
    }

    pub(super) fn may_hide_a_read(&self) -> bool {
        self.hidden_reads
            .iter()
            .any(|symbol| self.is_bound[symbol.index()])
            || !self.reading_calls(&self.hidden_reads).is_empty()
    }

    pub(super) fn with_hash_calls(mut self) -> Option<Self> {
        let facts = &mut self;
        let reads_a_function = facts
            .texts_read
            .iter()
            .any(|symbol| facts.is_bound[symbol.index()]);
        let reading_calls = facts.reading_calls(&facts.texts_read);
        if reading_calls.is_empty() && !reads_a_function {
            return None;
        }
        facts.spread_hashing();
        facts.hash_calls = reading_calls
            .into_iter()
            .filter(|(callee, _)| facts.hashing(*callee))
            .map(|(_, call)| call)
            .collect();
        (reads_a_function || !facts.hash_calls.is_empty()).then_some(self)
    }

    pub(super) fn function_at(&self, index: usize) -> Span {
        self.functions[index].span
    }

    fn enter(&mut self, span: Span, params: &FormalParameters<'_>) {
        let index = self.functions.len();
        let named = self.naming.take_if(|(_, named)| *named == span);
        for (position, param) in params.items.iter().enumerate() {
            if let BindingPattern::BindingIdentifier(id) = &param.pattern {
                if let Some(symbol) = id.symbol_id.get() {
                    self.params[symbol.index()] = Some((index, position));
                }
            }
        }
        self.functions.push(FunctionFact {
            span,
            names: Vec::new(),
            parent: self.open.last().copied(),
            hashes: false,
        });
        if let Some((symbol, _)) = named {
            self.bind(symbol, index);
        }
        self.open.push(index);
    }

    fn name(&mut self, holder: Option<Holder<'a>>, value: &Expression<'a>) {
        let Some(holder) = holder else {
            return;
        };
        match (holder, function_span(value)) {
            (Holder::Symbol(symbol), Some(span)) => self.naming = Some((symbol, span)),
            (_, Some(_)) => {}
            (holder, None) => self.values.push(ValueFact {
                span: value.span(),
                holder: Some(holder),
            }),
        }
    }

    fn compared(&mut self, span: Span) {
        self.values.push(ValueFact { span, holder: None });
    }

    fn call(&mut self, it: &CallExpression<'_>, callee: SymbolId) {
        self.sites.push(CallSite {
            callee,
            owner: self.open.last().copied(),
            start: it.span.start,
        });
        let arguments = argument_symbols(&it.arguments, self.scoping);
        if !arguments.is_empty() {
            self.calls.push(CallFact {
                span: it.span,
                callee,
                arguments,
            });
        }
    }

    fn bind(&mut self, symbol: SymbolId, index: usize) {
        self.is_bound[symbol.index()] = true;
        self.bound.entry(symbol).or_default().push(index);
        self.functions[index].names.push(symbol);
    }

    fn mark_hashing(&mut self, from: usize) {
        let mut at = Some(from);
        while let Some(index) = at.filter(|index| !self.functions[*index].hashes) {
            self.functions[index].hashes = true;
            self.newly_hashing.push(index);
            at = self.functions[index].parent;
        }
    }

    pub(super) fn hashing(&self, symbol: SymbolId) -> bool {
        self.bound
            .get(&symbol)
            .is_some_and(|bound| bound.iter().any(|index| self.functions[*index].hashes))
    }

    fn spread_hashing(&mut self) {
        let callers = Chains::of(
            self.scoping.symbols_len(),
            self.sites.iter().map(|site| Some(site.callee.index())),
        );
        while let Some(index) = self.newly_hashing.pop() {
            for name in std::mem::take(&mut self.functions[index].names) {
                for site in callers.at(name.index()) {
                    if let Some(owner) = self.sites[site].owner {
                        self.mark_hashing(owner);
                    }
                }
            }
        }
    }

    fn reading(
        &self,
        read: &FxHashSet<(usize, usize)>,
        callee: SymbolId,
        at: usize,
    ) -> Option<usize> {
        let mut bound = self.bound.get(&callee)?.iter().copied();
        bound.find(|function| read.contains(&(*function, at)))
    }

    fn params_read(&self, texts_read: &[SymbolId]) -> FxHashSet<(usize, usize)> {
        let mut read: FxHashSet<(usize, usize)> = texts_read
            .iter()
            .filter_map(|symbol| self.params[symbol.index()])
            .collect();
        if read.is_empty() {
            return read;
        }
        let mut passed: Vec<((usize, usize), SymbolId, usize)> = self
            .calls
            .iter()
            .filter(|call| self.is_bound[call.callee.index()])
            .flat_map(|call| {
                call.arguments.iter().filter_map(|(at, symbol)| {
                    Some((self.params[symbol.index()]?, call.callee, *at))
                })
            })
            .collect();
        for _ in 0..MAX_ROUNDS {
            let (reading, rest): (Vec<_>, Vec<_>) = passed
                .into_iter()
                .partition(|(_, callee, at)| self.reading(&read, *callee, *at).is_some());
            if reading.is_empty() {
                break;
            }
            read.extend(reading.into_iter().map(|(param, _, _)| param));
            passed = rest;
        }
        read
    }

    fn reading_calls(&self, texts_read: &[SymbolId]) -> Vec<(SymbolId, HashCall)> {
        let read = self.params_read(texts_read);
        if read.is_empty() {
            return Vec::new();
        }
        self.calls
            .iter()
            .flat_map(|call| {
                call.arguments
                    .iter()
                    .filter(|(_, target)| self.is_bound[target.index()])
                    .filter_map(|(at, target)| {
                        let reader = self.reading(&read, call.callee, *at)?;
                        let found = HashCall {
                            span: call.span,
                            target: *target,
                            reader: self.functions[reader].span,
                        };
                        Some((call.callee, found))
                    })
            })
            .collect()
    }

    pub(super) fn hash_starts(&self) -> Starts {
        let hashing: FxHashSet<SymbolId> = self
            .bound
            .keys()
            .copied()
            .filter(|symbol| self.hashing(*symbol))
            .collect();
        Starts::of(
            self.sites
                .iter()
                .filter(|site| self.is_bound[site.callee.index()])
                .filter(|site| hashing.contains(&site.callee))
                .map(|site| site.start)
                .chain(self.code_unit_reads.iter().copied()),
        )
    }
}

struct FactScan<'f, 's, 'a> {
    facts: &'f mut Facts<'s, 'a>,
}

fn reads_code_units(it: &MemberExpression<'_>) -> bool {
    match it {
        MemberExpression::StaticMemberExpression(m) => {
            !m.optional && CODE_UNIT_READS.contains(&m.property.name.as_str())
        }
        MemberExpression::ComputedMemberExpression(m) => {
            !m.optional && text_key(&m.expression).is_some_and(|key| CODE_UNIT_READS.contains(&key))
        }
        MemberExpression::PrivateFieldExpression(_) => false,
    }
}

impl<'a> VisitJs<'a> for FactScan<'_, '_, 'a> {
    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.facts.enter(it.span, &it.params);
        if let Some(symbol) = it.id.as_ref().and_then(|id| id.symbol_id.get()) {
            self.facts.bind(symbol, self.facts.functions.len() - 1);
        }
        let guard = guard(it, self.facts.scoping);
        self.facts.guards.extend(guard);
        walk_js::walk_function(self, it, flags);
        self.facts.open.pop();
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.facts.enter(it.span, &it.params);
        walk_js::walk_arrow_function_expression(self, it);
        self.facts.open.pop();
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) {
            self.facts
                .name(id.symbol_id.get().map(Holder::Symbol), init);
        }
        walk_js::walk_variable_declarator(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        let holder = holder_of(&it.left, self.facts.scoping);
        walk_js::walk_assignment_target(self, &it.left);
        self.facts.name(holder, &it.right);
        self.visit_expression(&it.right);
    }

    fn visit_member_expression(&mut self, it: &MemberExpression<'a>) {
        if reads_code_units(it) {
            self.facts.code_unit_reads.push(it.span().start);
            if let Some(owner) = self.facts.open.last().copied() {
                self.facts.mark_hashing(owner);
            }
        }
        walk_js::walk_member_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        let scoping = self.facts.scoping;
        match symbol_of(&it.callee, scoping) {
            Some(callee) => self.facts.call(it, callee),
            None => {
                self.facts.texts_read.extend(text_read_by_call(it, scoping));
                self.facts
                    .hidden_reads
                    .extend(text_read_by_hidden_key(it, scoping));
            }
        }
        walk_js::walk_call_expression(self, it);
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        let read = text_read_by_new(it, self.facts.scoping);
        self.facts.texts_read.extend(read);
        walk_js::walk_new_expression(self, it);
    }

    fn visit_binary_expression(&mut self, it: &BinaryExpression<'a>) {
        let read = text_read_by_sum(it, self.facts.scoping);
        self.facts.texts_read.extend(read);
        if it.operator.is_equality() {
            self.facts.compared(it.span);
        }
        walk_js::walk_binary_expression(self, it);
    }

    fn visit_template_literal(&mut self, it: &TemplateLiteral<'a>) {
        let read = texts_read_by_template(it, self.facts.scoping);
        self.facts.texts_read.extend(read);
        walk_js::walk_template_literal(self, it);
    }

    fn visit_switch_statement(&mut self, it: &SwitchStatement<'a>) {
        self.facts.compared(it.discriminant.span());
        for test in it.cases.iter().filter_map(|case| case.test.as_ref()) {
            self.facts.compared(test.span());
        }
        walk_js::walk_switch_statement(self, it);
    }
}
