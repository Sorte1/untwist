use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::print::expression_text;

use super::envelope::{chosen, coercion_text, fresh_object};
use super::sandbox::{closed_over, names, Parts};
use crate::bindings::resolved_symbol;
use crate::pure_calls::simple_params;

#[derive(Clone, Copy)]
pub(super) struct Binding<'k, 'a> {
    pub(super) symbol: SymbolId,
    pub(super) value: &'k Expression<'a>,
    pub(super) declarator: Span,
    pub(super) statement: usize,
}

pub(super) struct Flat<'k, 'a> {
    pub(super) texts: Vec<Binding<'k, 'a>>,
    pub(super) decoders: Vec<Binding<'k, 'a>>,
    pub(super) idle: Vec<Span>,
    pub(super) ready: usize,
}

pub(super) struct Mentions<'s> {
    scoping: &'s Scoping,
    watched: &'s FxHashSet<SymbolId>,
    pub(super) found: FxHashMap<SymbolId, Vec<Span>>,
}

impl<'s> Mentions<'s> {
    pub(super) fn new(scoping: &'s Scoping, watched: &'s FxHashSet<SymbolId>) -> Self {
        Mentions {
            scoping,
            watched,
            found: FxHashMap::default(),
        }
    }
}

impl<'a> Visit<'a> for Mentions<'_> {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if let Some(symbol) = resolved_symbol(it, self.scoping).filter(|s| self.watched.contains(s))
        {
            self.found.entry(symbol).or_default().push(it.span);
        }
    }
}

fn read_only(scoping: &Scoping, symbol: SymbolId) -> bool {
    scoping.symbol_scope_id(symbol) == scoping.root_scope_id()
        && scoping.symbol_redeclarations(symbol).is_empty()
        && scoping
            .get_resolved_references(symbol)
            .all(|reference| reference.is_read() && !reference.is_write())
}

fn single_bindings<'k, 'a>(program: &'k Program<'a>, scoping: &Scoping) -> Vec<Binding<'k, 'a>> {
    let exported = crate::afterpack_module::exported_symbols(program, scoping);
    let mut found = Vec::new();
    for (statement, item) in program.body.iter().enumerate() {
        let Statement::VariableDeclaration(declaration) = item else {
            continue;
        };
        for declarator in &declaration.declarations {
            let (BindingPattern::BindingIdentifier(id), Some(value)) =
                (&declarator.id, &declarator.init)
            else {
                continue;
            };
            let Some(symbol) = id.symbol_id.get() else {
                continue;
            };
            if read_only(scoping, symbol) && !exported.contains(&symbol) {
                found.push(Binding {
                    symbol,
                    value: chosen(value, 0),
                    declarator: declarator.span,
                    statement,
                });
            }
        }
    }
    found
}

fn decoder_shape(value: &Expression<'_>) -> bool {
    matches!(value.without_parentheses(), Expression::ArrowFunctionExpression(arrow)
        if !arrow.r#async && simple_params(&arrow.params).is_some())
}

fn mentioned(
    value: &Expression<'_>,
    scoping: &Scoping,
    texts: &FxHashSet<SymbolId>,
) -> Vec<SymbolId> {
    let mut mentions = Mentions::new(scoping, texts);
    mentions.visit_expression(value);
    mentions.found.into_keys().collect()
}

pub(super) fn find<'k, 'a>(program: &'k Program<'a>, scoping: &Scoping) -> Option<Flat<'k, 'a>> {
    let bindings = single_bindings(program, scoping);
    let candidates: Vec<Binding<'k, 'a>> = bindings
        .iter()
        .copied()
        .filter(|b| !fresh_object(b.value) && coercion_text(b.value, scoping, 0))
        .collect();
    let symbols: FxHashSet<SymbolId> = candidates.iter().map(|b| b.symbol).collect();
    let listed: Vec<SymbolId> = symbols.iter().copied().collect();
    let mut used: FxHashSet<SymbolId> = FxHashSet::default();
    let mut decoders = Vec::new();
    for binding in &bindings {
        if !decoder_shape(binding.value) || !closed_over(binding.value, scoping, &listed) {
            continue;
        }
        let reads = mentioned(binding.value, scoping, &symbols);
        if !reads.is_empty() {
            used.extend(reads);
            decoders.push(*binding);
        }
    }
    let idle = candidates
        .iter()
        .filter(|b| scoping.get_resolved_reference_ids(b.symbol).is_empty())
        .map(|b| b.declarator)
        .collect();
    let texts: Vec<Binding<'k, 'a>> = candidates
        .into_iter()
        .filter(|b| used.contains(&b.symbol))
        .collect();
    let ready = texts
        .iter()
        .chain(&decoders)
        .map(|binding| binding.statement)
        .max()?;
    Some(Flat {
        texts,
        decoders,
        idle,
        ready,
    })
}

fn symbols_of(bindings: &[Binding<'_, '_>]) -> Vec<SymbolId> {
    bindings.iter().map(|binding| binding.symbol).collect()
}

fn values_of(bindings: &[Binding<'_, '_>]) -> String {
    bindings
        .iter()
        .map(|binding| expression_text(binding.value))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn parts(flat: &Flat<'_, '_>, scoping: &Scoping) -> Parts {
    Parts {
        outer_names: names(scoping, &symbols_of(&flat.texts)),
        outer_texts: values_of(&flat.texts),
        decoder_names: names(scoping, &symbols_of(&flat.decoders)),
        decoder_texts: values_of(&flat.decoders),
    }
}

pub(super) fn spans_within(spans: &[Span], regions: &[Span]) -> bool {
    spans.iter().all(|span| {
        regions
            .iter()
            .any(|region| region.start <= span.start && span.end <= region.end)
    })
}

pub(super) fn value_spans(bindings: &[Binding<'_, '_>]) -> Vec<Span> {
    bindings
        .iter()
        .map(|binding| binding.value.span())
        .collect()
}
