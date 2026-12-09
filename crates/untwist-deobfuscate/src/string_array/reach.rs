use oxc_syntax::symbol::SymbolFlags;

use super::*;
use crate::calls::agnostic::{global_reach, ReachWatch};
use untwist_eval::value::JsString;

pub(super) struct Candidate<'k> {
    pub(super) symbol: SymbolId,
    pub(super) statement: Span,
    pub(super) reads: &'k [(Span, usize)],
}

pub(super) struct Kept {
    pub(super) symbols: FxHashSet<SymbolId>,
    pub(super) declared: FxHashSet<SymbolId>,
    pub(super) notes: Vec<(&'static str, Span)>,
    pub(super) observed: Option<Span>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Visible {
    Nested,
    Lexical,
    Property,
}

struct InputScope {
    globals: bool,
    dynamic: DynamicScopes,
}

impl InputScope {
    fn of(program: &Program<'_>, cx: &Cx<'_, '_>) -> Self {
        Self {
            globals: !cx.opts.nested_root && !untwist_core::semantic::has_module_syntax(program),
            dynamic: DynamicScopes::of(cx.scoping()),
        }
    }

    fn visible(&self, scoping: &Scoping, symbol: SymbolId) -> Visible {
        if !self.globals || scoping.symbol_scope_id(symbol) != scoping.root_scope_id() {
            return Visible::Nested;
        }
        let property = SymbolFlags::FunctionScopedVariable.union(SymbolFlags::Function);
        if scoping.symbol_flags(symbol).intersects(property) {
            Visible::Property
        } else {
            Visible::Lexical
        }
    }

    fn local_refusal(&self, scoping: &Scoping, symbol: SymbolId) -> Option<&'static str> {
        let scope = scoping.symbol_scope_id(symbol);
        let nested = self.visible(scoping, symbol) == Visible::Nested;
        if nested && scoping.scope_flags(scope).contains_direct_eval() {
            return Some(notes::SIMPLE_ARRAY_DIRECT_EVAL);
        }
        self.dynamic
            .sees_with(scoping, symbol)
            .then_some(notes::SIMPLE_ARRAY_WITH)
    }
}

pub(super) fn reached(
    program: &Program<'_>,
    cx: &Cx<'_, '_>,
    candidates: &[Candidate<'_>],
) -> Kept {
    let scope = InputScope::of(program, cx);
    let scoping = cx.scoping();
    let mut kept = Kept {
        symbols: FxHashSet::default(),
        declared: FxHashSet::default(),
        notes: Vec::new(),
        observed: None,
    };
    for candidate in candidates {
        if let Some(note) = scope.local_refusal(scoping, candidate.symbol) {
            kept.symbols.insert(candidate.symbol);
            kept.notes.push((note, candidate.statement));
        }
    }
    let globals: Vec<(&Candidate<'_>, Visible)> = candidates
        .iter()
        .filter(|candidate| !kept.symbols.contains(&candidate.symbol))
        .map(|candidate| (candidate, scope.visible(scoping, candidate.symbol)))
        .filter(|(_, visible)| *visible != Visible::Nested)
        .collect();
    judge_globals(
        program,
        scoping,
        (&globals, cx.opts.unsafe_transforms),
        &mut kept,
    );
    kept
}

fn string_reads(
    program: &Program<'_>,
    globals: &[(&Candidate<'_>, Visible)],
) -> Vec<(Span, JsString)> {
    let read: Vec<&Candidate<'_>> = globals
        .iter()
        .map(|(candidate, _)| *candidate)
        .filter(|candidate| !candidate.reads.is_empty())
        .collect();
    let wanted: Vec<Span> = read.iter().map(|candidate| candidate.statement).collect();
    let statements = statements_at(program, &wanted);
    let mut out = Vec::new();
    for (candidate, statement) in read.iter().zip(statements) {
        let Some(elements) = statement.and_then(array_elements) else {
            continue;
        };
        out.extend(
            candidate
                .reads
                .iter()
                .filter_map(|(span, index)| match elements.get(*index) {
                    Some(ArrayExpressionElement::StringLiteral(text)) => {
                        Some((*span, JsString::from_str(text.value.as_str()?)))
                    }
                    _ => None,
                }),
        );
    }
    out
}

fn judge_globals(
    program: &Program<'_>,
    scoping: &Scoping,
    (globals, unsafe_lane): (&[(&Candidate<'_>, Visible)], bool),
    kept: &mut Kept,
) {
    if globals.is_empty() {
        return;
    }
    let name = |(candidate, _): &(&Candidate<'_>, Visible)| scoping.symbol_name(candidate.symbol);
    let names: Vec<&str> = globals.iter().map(name).collect();
    let props: Vec<&str> = globals
        .iter()
        .filter(|(_, visible)| *visible == Visible::Property)
        .map(name)
        .collect();
    let watch = ReachWatch {
        names: &names,
        props: &props,
        fns: &[],
        observe: true,
    };
    let mut texts = string_reads(program, globals);
    if unsafe_lane {
        let known: FxHashMap<Span, JsString> = texts.iter().cloned().collect();
        texts.extend(super::reversed::reversed_texts(program, &known));
    }
    let resolve: FxHashMap<Span, &JsString> =
        texts.iter().map(|(span, text)| (*span, text)).collect();
    let found = global_reach(program, scoping, (Some(&resolve), &[]), watch);
    if let Some(span) = found.reach {
        kept.symbols
            .extend(globals.iter().map(|(candidate, _)| candidate.symbol));
        kept.notes.push((notes::SIMPLE_ARRAY_GLOBAL_REACH, span));
    } else if let Some(span) = found.observed.filter(|_| !props.is_empty()) {
        kept.declared.extend(
            globals
                .iter()
                .filter(|(_, visible)| *visible == Visible::Property)
                .map(|(candidate, _)| candidate.symbol),
        );
        kept.observed = Some(span);
    }
}
