use std::ops::Range;

use oxc_ast::ast::*;
use oxc_ast_visit::VisitJs;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use super::dispatcher::{self, Lists};
use super::integrity_guard::{guard, Guard};
use super::scan::Scan;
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
    arguments: Range<usize>,
}

#[derive(Default)]
struct Passed {
    params: Vec<((usize, usize), SymbolId, usize)>,
    functions: Vec<(SymbolId, SymbolId, usize, Span)>,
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
    arguments: Vec<(usize, SymbolId)>,
    passed: Passed,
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

fn argument_symbols<'c>(
    arguments: &'c [Argument<'_>],
    scoping: &'c Scoping,
) -> impl Iterator<Item = (usize, SymbolId)> + 'c {
    arguments
        .iter()
        .take_while(|argument| !matches!(argument, Argument::SpreadElement(_)))
        .enumerate()
        .filter_map(|(at, argument)| Some((at, symbol_of(argument.as_expression()?, scoping)?)))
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
    #[inline(never)]
    pub(super) fn of(program: &Program<'a>, scoping: &'s Scoping) -> Option<Self> {
        let facts = Self {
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
            arguments: Vec::new(),
            passed: Passed::default(),
            sites: Vec::new(),
            code_unit_reads: Vec::new(),
            guards: Vec::new(),
            values: Vec::new(),
            hash_calls: Vec::new(),
        };
        let lists = dispatcher::is_hinted(program).then(|| Lists::new(scoping));
        let mut scan = Scan {
            facts: Some(facts),
            lists,
        };
        scan.visit_program(program);
        if scan.lists.is_some_and(|lists| lists.is_empty()) {
            dispatcher::remember_none(program);
        }
        let mut facts = scan.facts?;
        facts.passed = facts.passed();
        Some(facts)
    }

    #[inline(never)]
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

    pub(super) fn may_hide_a_read(&mut self) -> bool {
        let calls = self.reading_calls(&self.hidden_reads);
        if calls.is_empty() {
            return false;
        }
        self.spread_hashing();
        calls.iter().any(|(callee, _)| self.hashing(*callee))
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

    pub(super) fn enter_function(&mut self, it: &Function<'_>) {
        self.enter(it.span, &it.params);
        if let Some(symbol) = it.id.as_ref().and_then(|id| id.symbol_id.get()) {
            self.bind(symbol, self.functions.len() - 1);
        }
        self.guards.extend(guard(it, self.scoping));
    }

    pub(super) fn leave(&mut self) {
        self.open.pop();
    }

    pub(super) fn declared(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) {
            self.name(id.symbol_id.get().map(Holder::Symbol), init);
        }
    }

    pub(super) fn assigned(&mut self, it: &AssignmentExpression<'a>) {
        self.name(holder_of(&it.left, self.scoping), &it.right);
    }

    pub(super) fn member(&mut self, it: &MemberExpression<'_>) {
        if reads_code_units(it) {
            self.code_unit_reads.push(it.span().start);
            if let Some(owner) = self.open.last().copied() {
                self.mark_hashing(owner);
            }
        }
    }

    pub(super) fn called(&mut self, it: &CallExpression<'_>) {
        let scoping = self.scoping;
        match symbol_of(&it.callee, scoping) {
            Some(callee) => self.call(it, callee),
            None => {
                self.texts_read.extend(text_read_by_call(it, scoping));
                self.hidden_reads
                    .extend(text_read_by_hidden_key(it, scoping));
            }
        }
    }

    pub(super) fn constructed(&mut self, it: &NewExpression<'_>) {
        self.texts_read.extend(text_read_by_new(it, self.scoping));
    }

    pub(super) fn combined(&mut self, it: &BinaryExpression<'_>) {
        self.texts_read.extend(text_read_by_sum(it, self.scoping));
        if it.operator.is_equality() {
            self.compared(it.span);
        }
    }

    pub(super) fn templated(&mut self, it: &TemplateLiteral<'_>) {
        self.texts_read
            .extend(texts_read_by_template(it, self.scoping));
    }

    pub(super) fn switched(&mut self, it: &SwitchStatement<'_>) {
        self.compared(it.discriminant.span());
        for test in it.cases.iter().filter_map(|case| case.test.as_ref()) {
            self.compared(test.span());
        }
    }

    pub(super) fn enter(&mut self, span: Span, params: &FormalParameters<'_>) {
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
        let from = self.arguments.len();
        self.arguments
            .extend(argument_symbols(&it.arguments, self.scoping));
        let arguments = from..self.arguments.len();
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

    #[inline(never)]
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

    #[inline(never)]
    fn passed(&self) -> Passed {
        let mut passed = Passed::default();
        let to_a_function = |call: &&CallFact| self.is_bound[call.callee.index()];
        for call in self.calls.iter().filter(to_a_function) {
            for (at, symbol) in &self.arguments[call.arguments.clone()] {
                if let Some(param) = self.params[symbol.index()] {
                    passed.params.push((param, call.callee, *at));
                }
                if self.is_bound[symbol.index()] {
                    let function = (*symbol, call.callee, *at, call.span);
                    passed.functions.push(function);
                }
            }
        }
        passed
    }

    #[inline(never)]
    fn params_read(&self, texts_read: &[SymbolId]) -> FxHashSet<(usize, usize)> {
        let mut read: FxHashSet<(usize, usize)> = texts_read
            .iter()
            .filter_map(|symbol| self.params[symbol.index()])
            .collect();
        if read.is_empty() {
            return read;
        }
        let mut passed = self.passed.params.clone();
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

    #[inline(never)]
    fn reading_calls(&self, texts_read: &[SymbolId]) -> Vec<(SymbolId, HashCall)> {
        let read = self.params_read(texts_read);
        if read.is_empty() {
            return Vec::new();
        }
        self.passed
            .functions
            .iter()
            .filter_map(|(target, callee, at, span)| {
                let reader = self.reading(&read, *callee, *at)?;
                let found = HashCall {
                    span: *span,
                    target: *target,
                    reader: self.functions[reader].span,
                };
                Some((*callee, found))
            })
            .collect()
    }

    #[inline(never)]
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
