use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;
use untwist_core::print::expression_text;
use untwist_core::semantic::is_foreign_global;
use untwist_eval::fold::Const;

use super::envelope::Envelope;
use super::sandbox::Sandbox;
use crate::bindings::resolved_symbol;
use crate::pure_calls::literal_data;

const GLOBAL: &str = "globalThis";

pub(super) struct Plan {
    pub(super) statement: usize,
    pub(super) wrappers: usize,
    pub(super) decoded: Vec<(Span, Const)>,
    pub(super) unwrap: bool,
    pub(super) globals: Vec<Span>,
}

struct Uses<'s> {
    scoping: &'s Scoping,
    decoders: &'s [SymbolId],
    outer: &'s [SymbolId],
    global: SymbolId,
    sites: Vec<(SymbolId, Span, String)>,
    outer_used: bool,
    globals: Vec<Span>,
    global_deleted: bool,
}

fn call_text(callee: &str, call: &CallExpression<'_>) -> String {
    let arguments: Vec<String> = call
        .arguments
        .iter()
        .filter_map(Argument::as_expression)
        .map(expression_text)
        .collect();
    format!("{callee}({})", arguments.join(", "))
}

fn literal_call(call: &CallExpression<'_>) -> bool {
    !call.optional
        && call.arguments.iter().all(|argument| {
            argument
                .as_expression()
                .is_some_and(|expr| literal_data(expr, true))
        })
}

impl<'a> Visit<'a> for Uses<'_> {
    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if let Expression::Identifier(callee) = &it.callee {
            let symbol = resolved_symbol(callee, self.scoping);
            if let Some(symbol) = symbol.filter(|s| self.decoders.contains(s)) {
                if literal_call(it) {
                    self.sites
                        .push((symbol, it.span, call_text(callee.name.as_str(), it)));
                }
            }
        }
        walk::walk_call_expression(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if it.operator == UnaryOperator::Delete {
            if let Expression::Identifier(id) = it.argument.without_parentheses() {
                self.global_deleted |= resolved_symbol(id, self.scoping) == Some(self.global);
            }
        }
        walk::walk_unary_expression(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let Some(symbol) = resolved_symbol(it, self.scoping) else {
            return;
        };
        if self.outer.contains(&symbol) {
            self.outer_used = true;
        }
        if symbol == self.global {
            self.globals.push(it.span);
        }
    }
}

fn every_reference_read(scoping: &Scoping, symbol: SymbolId) -> bool {
    scoping
        .get_resolved_references(symbol)
        .all(|reference| reference.is_read() && !reference.is_write())
}

fn global_name_free(scoping: &Scoping) -> bool {
    let declared = scoping.symbol_names().any(|name| name == GLOBAL);
    let written = scoping
        .root_unresolved_references()
        .get(GLOBAL)
        .is_some_and(|ids| ids.iter().any(|id| scoping.get_reference(*id).is_write()));
    !declared && !written && !is_foreign_global(GLOBAL)
}

pub(super) fn plan(envelope: &Envelope<'_, '_>, scoping: &Scoping, strict: bool) -> Option<Plan> {
    if !envelope
        .decoder_params
        .iter()
        .chain(&envelope.outer_params)
        .all(|symbol| every_reference_read(scoping, *symbol))
    {
        return None;
    }
    let mut uses = Uses {
        scoping,
        decoders: &envelope.decoder_params,
        outer: &envelope.outer_params,
        global: envelope.global_param,
        sites: Vec::new(),
        outer_used: false,
        globals: Vec::new(),
        global_deleted: false,
    };
    uses.visit_call_expression(envelope.global);
    let sandbox = Sandbox::new(envelope, scoping, strict)?;
    let mut decoded = Vec::with_capacity(uses.sites.len());
    let mut counted: FxHashMap<SymbolId, usize> = FxHashMap::default();
    for (symbol, span, call) in &uses.sites {
        if let Some(value) = sandbox.decode(call) {
            decoded.push((*span, value));
            *counted.entry(*symbol).or_default() += 1;
        }
    }
    if decoded.is_empty() {
        return None;
    }
    let every_use_decoded = envelope.decoder_params.iter().all(|symbol| {
        counted.get(symbol).copied().unwrap_or(0)
            == scoping.get_resolved_reference_ids(*symbol).len()
    });
    let unwrap = every_use_decoded && !uses.outer_used;
    let global_free = !uses.global_deleted
        && every_reference_read(scoping, envelope.global_param)
        && global_name_free(scoping);
    let globals = if unwrap && global_free {
        uses.globals
    } else {
        Vec::new()
    };
    Some(Plan {
        statement: envelope.statement,
        wrappers: envelope.wrappers,
        decoded,
        unwrap,
        globals,
    })
}
