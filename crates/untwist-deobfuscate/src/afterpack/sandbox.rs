use oxc_allocator::{Allocator, CloneIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span, SPAN};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;
use untwist_core::print::expression_text;
use untwist_eval::fold::Const;
use untwist_eval::refuse_program_dead_zones;

use super::envelope::Envelope;
use crate::bindings::resolved_symbol;

const EVAL_FUEL: u64 = 2_000_000;
const EVAL_HEAP: u64 = 1 << 22;
const TOTAL_FUEL: u64 = 16 * EVAL_FUEL;

pub(super) struct Sandbox<'s> {
    allocator: &'s Allocator,
    program: Program<'s>,
    fuel: u64,
    spent: bool,
    memo: FxHashMap<String, Option<Const>>,
}

struct Closed<'s> {
    scoping: &'s Scoping,
    region: Span,
    outer: &'s [SymbolId],
    closed: bool,
}

impl<'a> Visit<'a> for Closed<'_> {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let inside = |symbol: SymbolId| {
            let declared = self.scoping.symbol_span(symbol);
            self.region.start <= declared.start && declared.end <= self.region.end
        };
        let known = resolved_symbol(it, self.scoping)
            .is_some_and(|symbol| self.outer.contains(&symbol) || inside(symbol));
        self.closed &= known;
    }

    fn visit_this_expression(&mut self, _it: &ThisExpression) {
        self.closed = false;
    }
}

pub(super) fn names(scoping: &Scoping, symbols: &[SymbolId]) -> String {
    symbols
        .iter()
        .map(|symbol| scoping.symbol_name(*symbol))
        .collect::<Vec<_>>()
        .join(", ")
}

fn texts(arguments: &[Argument<'_>]) -> Option<String> {
    let parts: Option<Vec<String>> = arguments
        .iter()
        .map(|argument| argument.as_expression().map(expression_text))
        .collect();
    Some(parts?.join(", "))
}

fn region(arguments: &[Argument<'_>]) -> Option<Span> {
    let first = arguments.first()?.span();
    let last = arguments.last()?.span();
    Some(Span::new(first.start, last.end))
}

pub(super) fn closed_over(value: &Expression<'_>, scoping: &Scoping, outer: &[SymbolId]) -> bool {
    let mut check = Closed {
        scoping,
        region: value.span(),
        outer,
        closed: true,
    };
    check.visit_expression(value);
    check.closed
}

fn closed(envelope: &Envelope<'_, '_>, decoders: &CallExpression<'_>, scoping: &Scoping) -> bool {
    let Some(region) = region(&decoders.arguments) else {
        return false;
    };
    let mut check = Closed {
        scoping,
        region,
        outer: &envelope.outer_params,
        closed: true,
    };
    for argument in &decoders.arguments {
        check.visit_argument(argument);
    }
    check.closed
}

pub(super) struct Parts {
    pub(super) outer_names: String,
    pub(super) outer_texts: String,
    pub(super) decoder_names: String,
    pub(super) decoder_texts: String,
}

impl<'s> Sandbox<'s> {
    pub(super) fn new(
        envelope: &Envelope<'_, '_>,
        scoping: &Scoping,
        strict: bool,
        allocator: &'s Allocator,
    ) -> Option<Self> {
        let decoders = envelope.decoders?;
        if !closed(envelope, decoders, scoping) {
            return None;
        }
        let parts = Parts {
            outer_names: names(scoping, &envelope.outer_params),
            outer_texts: texts(&envelope.outer.arguments)?,
            decoder_names: names(scoping, &envelope.decoder_params),
            decoder_texts: texts(&decoders.arguments)?,
        };
        Self::build(&parts, strict, allocator)
    }

    pub(super) fn build(parts: &Parts, strict: bool, allocator: &'s Allocator) -> Option<Self> {
        let prologue = if strict { "\"use strict\";\n" } else { "" };
        let text = format!(
            "{prologue}(({}) => (({}) => 0)({}))({});",
            parts.outer_names, parts.decoder_names, parts.decoder_texts, parts.outer_texts
        );
        let text = allocator.alloc_str(&text);
        let parsed = untwist_core::parse::parse_program(allocator, text);
        if !parsed.diagnostics.is_empty() {
            return None;
        }
        let program = parsed.program;
        refuse_program_dead_zones(&program).ok()?;
        let mut sandbox = Self {
            allocator,
            program,
            fuel: TOTAL_FUEL,
            spent: false,
            memo: FxHashMap::default(),
        };
        sandbox.slot()?;
        Some(sandbox)
    }

    fn slot(&mut self) -> Option<&mut Expression<'s>> {
        let Statement::ExpressionStatement(statement) = self.program.body.first_mut()? else {
            return None;
        };
        let outer = arrow_body(&mut statement.expression)?;
        arrow_body(outer)
    }

    fn call(&self, callee: &str, call: &CallExpression<'_>) -> Option<Expression<'s>> {
        let builder = AstBuilder::new(self.allocator);
        let mut arguments = AVec::new_in(&builder);
        for argument in &call.arguments {
            arguments.push(Argument::from(
                argument.as_expression()?.clone_in(self.allocator),
            ));
        }
        let name: &'s str = self.allocator.alloc_str(callee);
        let callee = Expression::new_identifier(SPAN, name, &builder);
        Some(Expression::new_call_expression(
            SPAN, callee, None, arguments, false, &builder,
        ))
    }

    pub(super) fn decode(
        &mut self,
        callee: &str,
        call: &CallExpression<'_>,
        key: &str,
    ) -> Option<Const> {
        if let Some(known) = self.memo.get(key) {
            return known.clone();
        }
        if self.spent {
            return None;
        }
        let expression = self.call(callee, call)?;
        *self.slot()? = expression;
        let fuel = self.fuel.min(EVAL_FUEL);
        let run = untwist_eval::reprinted_script_run_checked(&self.program, fuel, EVAL_HEAP);
        self.fuel = self.fuel.saturating_sub(run.steps);
        self.spent = run.steps >= fuel || self.fuel == 0;
        let value = match run.value {
            Some(Const::Str(value)) => Some(Const::Str(value)),
            _ => None,
        };
        self.memo.insert(key.to_string(), value.clone());
        value
    }
}

fn unparenthesized<'k, 'a>(expr: &'k mut Expression<'a>) -> &'k mut Expression<'a> {
    match expr {
        Expression::ParenthesizedExpression(inner) => unparenthesized(&mut inner.expression),
        other => other,
    }
}

fn arrow_body<'k, 'a>(expr: &'k mut Expression<'a>) -> Option<&'k mut Expression<'a>> {
    let Expression::CallExpression(call) = unparenthesized(expr) else {
        return None;
    };
    let Expression::ArrowFunctionExpression(arrow) = unparenthesized(&mut call.callee) else {
        return None;
    };
    arrow.get_expression_mut()
}
