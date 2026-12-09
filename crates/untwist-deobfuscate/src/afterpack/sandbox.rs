use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use untwist_core::print::expression_text;
use untwist_eval::fold::Const;

use super::envelope::Envelope;
use crate::bindings::resolved_symbol;

const EVAL_FUEL: u64 = 2_000_000;
const EVAL_HEAP: u64 = 1 << 22;

pub(super) struct Sandbox {
    head: String,
    tail: String,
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

fn names(scoping: &Scoping, symbols: &[SymbolId]) -> String {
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

fn closed(envelope: &Envelope<'_, '_>, scoping: &Scoping) -> bool {
    let Some(region) = region(&envelope.decoders.arguments) else {
        return false;
    };
    let mut check = Closed {
        scoping,
        region,
        outer: &envelope.outer_params,
        closed: true,
    };
    for argument in &envelope.decoders.arguments {
        check.visit_argument(argument);
    }
    check.closed
}

impl Sandbox {
    pub(super) fn new(
        envelope: &Envelope<'_, '_>,
        scoping: &Scoping,
        strict: bool,
    ) -> Option<Self> {
        if !closed(envelope, scoping) {
            return None;
        }
        let prologue = if strict { "\"use strict\";\n" } else { "" };
        let head = format!(
            "{prologue}(({}) => (({}) => ",
            names(scoping, &envelope.outer_params),
            names(scoping, &envelope.decoder_params)
        );
        let tail = format!(
            ")({}))({});",
            texts(&envelope.decoders.arguments)?,
            texts(&envelope.outer.arguments)?
        );
        Some(Self { head, tail })
    }

    pub(super) fn decode(&self, call: &str) -> Option<Const> {
        let text = format!("{}{call}{}", self.head, self.tail);
        let alloc = oxc_allocator::Allocator::default();
        let parsed = untwist_core::parse::parse_program(&alloc, &text);
        if !parsed.diagnostics.is_empty() {
            return None;
        }
        match untwist_eval::reprinted_script_value_untouched(&parsed.program, EVAL_FUEL, EVAL_HEAP)?
        {
            Const::Str(value) => Some(Const::Str(value)),
            _ => None,
        }
    }
}
