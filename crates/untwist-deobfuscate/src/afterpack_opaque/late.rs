use std::cell::Cell;

use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_eval::fold::Const;

use super::numeric::{Mode, Numeric, GLOBAL};
use super::prelude::{mentions_any, LateInfo, Piece, Prelude};
use super::uses::Uses;
use crate::afterpack_module::{copied_value, Late};
use crate::bindings::resolved_symbol;
use crate::error_text::ErrorText;

struct Chain<'s> {
    numeric: Numeric<'s>,
    pieces: Vec<Piece>,
    statements: Vec<Span>,
    first: FxHashMap<SymbolId, usize>,
    last: usize,
}

struct NamesGlobal<'s> {
    scoping: &'s Scoping,
    hit: bool,
}

impl<'a> Visit<'a> for NamesGlobal<'_> {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.hit |= it.name == GLOBAL && resolved_symbol(it, self.scoping).is_none();
    }
}

fn names_global(expr: &Expression<'_>, scoping: &Scoping) -> bool {
    let mut check = NamesGlobal {
        scoping,
        hit: false,
    };
    check.visit_expression(expr);
    check.hit
}

fn read_only(scoping: &Scoping, symbol: SymbolId) -> bool {
    scoping.symbol_redeclarations(symbol).is_empty()
        && scoping
            .get_resolved_references(symbol)
            .all(|reference| reference.is_read() && !reference.is_write())
}

impl Chain<'_> {
    fn aliases(&mut self) -> &mut FxHashSet<SymbolId> {
        match &mut self.numeric.mode {
            Mode::Late { aliases, .. } => aliases,
            _ => unreachable!(),
        }
    }

    fn known(&self) -> FxHashSet<SymbolId> {
        let mut known: FxHashSet<SymbolId> = self.numeric.values.keys().copied().collect();
        if let Mode::Late { aliases, .. } = &self.numeric.mode {
            known.extend(aliases.iter().copied());
        }
        known
    }

    fn relevant(&self, symbol: SymbolId, expr: &Expression<'_>) -> bool {
        let scoping = self.numeric.scoping;
        self.numeric.values.contains_key(&symbol)
            || mentions_any(expr, scoping, &self.known())
            || names_global(expr, scoping)
    }

    fn alias(&mut self, symbol: SymbolId, init: &Expression<'_>) -> bool {
        let scoping = self.numeric.scoping;
        let value = match init.without_parentheses() {
            Expression::CallExpression(call) => copied_value(call).unwrap_or(init),
            _ => init,
        };
        let global = matches!(value.without_parentheses(), Expression::Identifier(id)
            if id.name == GLOBAL && resolved_symbol(id, scoping).is_none());
        if global && read_only(scoping, symbol) && self.numeric.owns(symbol) {
            self.aliases().insert(symbol);
        }
        global
    }

    fn define(
        &mut self,
        symbol: SymbolId,
        expr: &Expression<'_>,
        span: Span,
        index: usize,
    ) -> bool {
        if span.is_empty() || !self.numeric.owns(symbol) || !self.relevant(symbol, expr) {
            return false;
        }
        if let Mode::Late { defining, .. } = &mut self.numeric.mode {
            *defining = Some(symbol);
        }
        let Some(value) = self.numeric.plain(expr) else {
            return false;
        };
        self.numeric.values.insert(symbol, value);
        self.pieces.push(Piece {
            span,
            defines: symbol,
        });
        self.first.entry(symbol).or_insert(index);
        self.last = index;
        true
    }

    fn declaration(&mut self, declaration: &VariableDeclaration<'_>, index: usize) {
        let mut all = true;
        for declarator in &declaration.declarations {
            let (Some(id), Some(init)) = (declarator.id.get_binding_identifier(), &declarator.init)
            else {
                all = false;
                continue;
            };
            let Some(symbol) = id.symbol_id.get() else {
                all = false;
                continue;
            };
            if self.alias(symbol, init) {
                all = false;
                continue;
            }
            all &= self.define(symbol, init, declarator.span, index);
        }
        if all {
            self.statements.push(declaration.span);
        }
    }

    fn assignment(&mut self, statement: &ExpressionStatement<'_>, index: usize) {
        let Expression::AssignmentExpression(assignment) = &statement.expression else {
            return;
        };
        let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
            return;
        };
        let Some(symbol) = resolved_symbol(target, self.numeric.scoping) else {
            return;
        };
        let plain = assignment.operator == AssignmentOperator::Assign
            && self.numeric.values.contains_key(&symbol);
        if plain && self.define(symbol, &assignment.right, statement.span, index) {
            self.statements.push(statement.span);
        }
    }
}

pub(super) fn find(program: &Program<'_>, scoping: &Scoping) -> Option<Prelude> {
    let scope = scoping.root_scope_id();
    let mut chain = Chain {
        numeric: Numeric {
            scoping,
            scope,
            params: Span::default(),
            values: FxHashMap::default(),
            touched_global: Cell::new(false),
            mode: Mode::Late {
                aliases: FxHashSet::default(),
                defining: None,
            },
        },
        pieces: Vec::new(),
        statements: Vec::new(),
        first: FxHashMap::default(),
        last: 0,
    };
    for (index, statement) in program.body.iter().enumerate() {
        match statement {
            Statement::VariableDeclaration(declaration) => chain.declaration(declaration, index),
            Statement::ExpressionStatement(expression) => chain.assignment(expression, index),
            _ => {}
        }
    }
    let opaque = chain.numeric.touched_global.get() && !chain.pieces.is_empty();
    opaque.then_some(Prelude {
        scope,
        values: chain.numeric.values,
        pieces: chain.pieces,
        statements: chain.statements,
        late: Some(LateInfo {
            first: chain.first,
            last: chain.last,
        }),
    })
}

struct EarlyFold<'s> {
    numeric: Numeric<'s>,
    early: Vec<Span>,
    folds: Vec<(Span, Const)>,
}

fn literal(value: &Const) -> bool {
    matches!(value, Const::Num(_) | Const::Bool(_) | Const::Undefined)
}

impl EarlyFold<'_> {
    fn holds_early(&self, span: Span) -> bool {
        let at = self.early.partition_point(|s| s.start < span.start);
        self.early
            .get(at)
            .is_some_and(|inner| inner.end <= span.end)
    }
}

impl<'a> Visit<'a> for EarlyFold<'_> {
    fn visit_expression(&mut self, it: &Expression<'a>) {
        if !self.holds_early(it.span()) {
            return;
        }
        if let Some(value) = self.numeric.plain(it).filter(literal) {
            self.folds.push((it.span(), value));
            return;
        }
        walk::walk_expression(self, it);
    }
}

fn early_folds(
    program: &Program<'_>,
    scoping: &Scoping,
    chain: FxHashSet<SymbolId>,
    mut early: Vec<Span>,
) -> Vec<(Span, Const)> {
    early.sort_by_key(|span| (span.start, span.end));
    let mut fold = EarlyFold {
        numeric: Numeric {
            scoping,
            scope: scoping.root_scope_id(),
            params: Span::default(),
            values: FxHashMap::default(),
            touched_global: Cell::new(false),
            mode: Mode::Early(chain),
        },
        early,
        folds: Vec::new(),
    };
    fold.visit_program(program);
    fold.folds
}

fn within_any(span: Span, regions: &[(Span, Const)]) -> bool {
    regions
        .iter()
        .any(|(region, _)| region.start <= span.start && span.end <= region.end)
}

pub(super) fn classify(
    program: &Program<'_>,
    scoping: &Scoping,
    preludes: &[Prelude],
    owners: &FxHashMap<SymbolId, usize>,
    uses: &mut Uses,
) -> Early {
    let Some(late) = Late::of(program, scoping) else {
        return Early::default();
    };
    let mut chain = FxHashSet::default();
    let mut early = Vec::new();
    for (symbol, reads) in uses.reads.iter_mut() {
        let Some(info) = owners.get(symbol).and_then(|i| preludes[*i].late.as_ref()) else {
            continue;
        };
        chain.insert(*symbol);
        let first = info.first.get(symbol).copied().unwrap_or(info.last);
        let mut kept = Vec::new();
        for read in reads.drain(..) {
            if read.piece.is_some() || late.after(read.span, info.last) {
                kept.push(read);
                continue;
            }
            let direct = !read.nested && late.index(read.span).is_some_and(|i| i < first);
            if direct {
                early.push((*symbol, read.span));
            } else {
                uses.stray.insert(*symbol);
            }
        }
        *reads = kept;
    }
    let spans = early.iter().map(|(_, span)| *span).collect();
    let folds = early_folds(program, scoping, chain, spans);
    for (symbol, span) in &early {
        if !within_any(*span, &folds) {
            uses.stray.insert(*symbol);
        }
    }
    Early {
        reads: early,
        folds,
    }
}

#[derive(Default)]
pub(super) struct Early {
    reads: Vec<(SymbolId, Span)>,
    folds: Vec<(Span, Const)>,
}

impl Early {
    pub(super) fn settle(self, printed: &ErrorText, uses: &mut Uses) -> Vec<(Span, Const)> {
        let dropped: Vec<Span> = self
            .reads
            .iter()
            .filter(|(_, span)| printed.prints(*span))
            .map(|(symbol, span)| {
                uses.stray.insert(*symbol);
                *span
            })
            .collect();
        self.folds
            .into_iter()
            .filter(|(region, _)| {
                !dropped
                    .iter()
                    .any(|span| region.start <= span.start && span.end <= region.end)
            })
            .collect()
    }
}
