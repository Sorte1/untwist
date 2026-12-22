use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use super::prelude::{piece_of, Piece};
use super::settle::value;
use crate::bindings::resolved_symbol;
use crate::error_text::ErrorText;
use crate::hooked::Hooks;
use untwist_core::semantic::AnnexBWrites;
use untwist_eval::fold::{fold_binary, Const};

const UNDEFINED: &str = "undefined";

const SELF_REACHING: [&str; 2] = ["arguments", "eval"];

pub(super) struct Read {
    pub(super) span: Span,
    pub(super) piece: Option<usize>,
    pub(super) printed: bool,
    pub(super) nested: bool,
}

#[derive(Default)]
pub(super) struct Uses {
    pub(super) reads: FxHashMap<SymbolId, Vec<Read>>,
    pub(super) stray: FxHashSet<SymbolId>,
}

struct Scan<'s> {
    scoping: &'s Scoping,
    owners: &'s FxHashMap<SymbolId, usize>,
    pieces: &'s [Vec<Piece>],
    self_reaching: Vec<Span>,
    uses: Uses,
    depth: u32,
    immediate: Option<Span>,
}

fn self_reaching(program: &Program<'_>) -> Vec<Span> {
    let mut found = Vec::new();
    let mut reference = |it: &IdentifierReference<'_>| {
        if SELF_REACHING.contains(&it.name.as_str()) {
            found.push(it.span);
        }
    };
    Hooks {
        reference: Some(&mut reference),
        ..Hooks::default()
    }
    .visit_program(program);
    found.sort_by_key(|span| (span.start, span.end));
    found
}

impl Scan<'_> {
    fn runs_again(&self, function: &Function<'_>) -> bool {
        let at = self
            .self_reaching
            .partition_point(|span| span.start < function.span.start);
        function.id.is_some()
            || self
                .self_reaching
                .first()
                .is_some_and(|span| span.is_empty())
            || self
                .self_reaching
                .get(at)
                .is_some_and(|span| span.end <= function.span.end)
    }

    fn invoked_once(&self, call: &CallExpression<'_>) -> Option<Span> {
        match call.callee.without_parentheses() {
            Expression::ArrowFunctionExpression(arrow) if !arrow.r#async => Some(arrow.span),
            Expression::FunctionExpression(function)
                if !function.r#async && !function.generator && !self.runs_again(function) =>
            {
                Some(function.span)
            }
            _ => None,
        }
    }

    fn symbol(&self, id: &IdentifierReference<'_>) -> Option<(SymbolId, usize)> {
        let symbol = resolved_symbol(id, self.scoping)?;
        Some((symbol, *self.owners.get(&symbol)?))
    }
}

impl<'a> Visit<'a> for Scan<'_> {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let Some((symbol, prelude)) = self.symbol(it) else {
            return;
        };
        if it.span.is_empty() {
            self.uses.stray.insert(symbol);
            return;
        }
        let piece = piece_of(&self.pieces[prelude], it.span);
        let written = it
            .reference_id
            .get()
            .is_some_and(|id| self.scoping.get_reference(id).is_write());
        if written {
            if piece.is_none() {
                self.uses.stray.insert(symbol);
            }
            return;
        }
        self.uses.reads.entry(symbol).or_default().push(Read {
            span: it.span,
            piece,
            printed: false,
            nested: self.depth > 0,
        });
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if !it.optional {
            self.immediate = self.invoked_once(it);
        }
        walk::walk_call_expression(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        let step = u32::from(self.immediate.take() != Some(it.span));
        self.depth += step;
        walk::walk_function(self, it, flags);
        self.depth -= step;
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        let step = u32::from(self.immediate.take() != Some(it.span));
        self.depth += step;
        walk::walk_arrow_function_expression(self, it);
        self.depth -= step;
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        self.depth += 1;
        walk::walk_class(self, it);
        self.depth -= 1;
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if it.operator == UnaryOperator::Delete {
            if let Expression::Identifier(id) = it.argument.without_parentheses() {
                if let Some((symbol, _)) = self.symbol(id) {
                    self.uses.stray.insert(symbol);
                }
            }
        }
        walk::walk_unary_expression(self, it);
    }
}

impl Uses {
    pub(super) fn mark_printed(
        &mut self,
        printed: &ErrorText,
        quoted: Option<&ErrorText>,
        tests: &FxHashSet<Span>,
    ) {
        for read in self.reads.values_mut().flatten() {
            let text = match quoted {
                Some(quoted) if tests.contains(&read.span) => quoted,
                _ => printed,
            };
            read.printed = text.prints(read.span);
        }
    }
}

fn test_parts<'k>(expr: &'k Expression<'_>) -> Option<(&'k IdentifierReference<'k>, Const)> {
    let Expression::BinaryExpression(binary) = expr.without_parentheses() else {
        return None;
    };
    if binary.operator != BinaryOperator::BitwiseXOR {
        return None;
    }
    match (
        binary.left.without_parentheses(),
        binary.right.without_parentheses(),
    ) {
        (Expression::Identifier(id), other) | (other, Expression::Identifier(id)) => {
            Some((id, value(other)?))
        }
        _ => None,
    }
}

struct Tests<'s> {
    scoping: &'s Scoping,
    values: &'s FxHashMap<SymbolId, Const>,
}

impl Tests<'_> {
    fn settled_to_zero(&self, expr: &Expression<'_>) -> Option<Span> {
        let (id, other) = test_parts(expr)?;
        let known = self.values.get(&resolved_symbol(id, self.scoping)?)?;
        match fold_binary(BinaryOperator::BitwiseXOR, known, &other)? {
            Const::Num(number) if number == 0.0 => Some(id.span),
            _ => None,
        }
    }

    fn chain(&self, expr: &Expression<'_>, spans: &mut Vec<Span>) -> bool {
        if let Some(span) = self.settled_to_zero(expr) {
            spans.push(span);
            return true;
        }
        match expr.without_parentheses() {
            Expression::LogicalExpression(logical) => {
                logical.operator == LogicalOperator::Or
                    && self.chain(&logical.left, spans)
                    && self.chain(&logical.right, spans)
            }
            _ => false,
        }
    }
}

fn is_nullish_literal(expr: &Expression<'_>) -> bool {
    match expr.without_parentheses() {
        Expression::NullLiteral(_) => true,
        Expression::Identifier(id) => id.name == UNDEFINED,
        Expression::UnaryExpression(unary) => unary.operator == UnaryOperator::Void,
        _ => false,
    }
}

pub(super) fn opaque_tests(
    program: &Program<'_>,
    scoping: &Scoping,
    values: &FxHashMap<SymbolId, Const>,
) -> FxHashSet<Span> {
    let tests = Tests { scoping, values };
    let mut spans = FxHashSet::default();
    let mut expression = |it: &Expression<'_>| {
        let Expression::LogicalExpression(logical) = it else {
            return;
        };
        if logical.operator != LogicalOperator::Or || is_nullish_literal(&logical.right) {
            return;
        }
        let mut found = Vec::new();
        if tests.chain(&logical.left, &mut found) {
            spans.extend(found);
        }
    };
    Hooks {
        expression: Some(&mut expression),
        ..Hooks::default()
    }
    .visit_program(program);
    spans.extend(super::predicate::reads(program));
    spans
}

pub(super) fn scan(
    program: &Program<'_>,
    scoping: &Scoping,
    owners: &FxHashMap<SymbolId, usize>,
    pieces: &[Vec<Piece>],
) -> Uses {
    let mut scan = Scan {
        scoping,
        owners,
        pieces,
        self_reaching: self_reaching(program),
        uses: Uses::default(),
        depth: 0,
        immediate: None,
    };
    scan.visit_program(program);
    let writes = AnnexBWrites::of(program, scoping);
    scan.uses
        .stray
        .extend(owners.keys().filter(|symbol| writes.may_write(**symbol)));
    scan.uses
}
