use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use untwist_core::visit_js::VisitJs;

use super::super::fingerprint;
use super::gen_pieces::Pieces;
use super::gen_shapes::{Part, TOP};
use super::prints::{self, CAP};
use super::runtime::Runtime;

#[derive(Clone, Copy)]
pub struct Probe {
    pub alias: SymbolId,
    pub source: SymbolId,
    pub at: usize,
}

pub fn constant(symbol: SymbolId, scoping: &Scoping) -> bool {
    scoping.symbol_redeclarations(symbol).is_empty()
        && scoping
            .get_resolved_references(symbol)
            .all(|reference| !reference.is_write())
}

pub(super) fn probe_of(
    symbol: SymbolId,
    program: &Program<'_>,
    runtime: &Runtime,
    scoping: &Scoping,
) -> Option<Probe> {
    constant(symbol, scoping).then_some(())?;
    let source = alias_source(symbol, program, runtime, scoping)?;
    let writes = scoping
        .get_resolved_references(source)
        .filter(|reference| reference.is_write())
        .count();
    if !scoping.symbol_redeclarations(source).is_empty() || writes == 0 {
        return None;
    }
    let at = program
        .body
        .iter()
        .take(runtime.opaque_at)
        .position(|statement| {
            matches!(statement, Statement::IfStatement(_))
                && writes_in(statement, source, scoping) == writes
                && fingerprint::of_statement(statement, scoping.root_scope_id(), scoping, CAP)
                    .is_some_and(|print| prints::inert(print.hash))
        })?;
    let statement = program.body.get(at)?;
    declared_in(statement)
        .iter()
        .all(|declared| {
            reads_in(statement, *declared, scoping)
                == scoping.get_resolved_reference_ids(*declared).len()
        })
        .then_some(Probe {
            alias: symbol,
            source,
            at,
        })
}

struct Declared {
    found: Vec<SymbolId>,
}

impl<'a> VisitJs<'a> for Declared {
    untwist_core::hooks!(visit_binding_identifier);

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.found.extend(it.symbol_id.get());
    }
}

fn declared_in(statement: &Statement<'_>) -> Vec<SymbolId> {
    let mut declared = Declared { found: Vec::new() };
    declared.visit_statement(statement);
    declared.found
}

pub fn probe(
    pieces: &Pieces,
    program: &Program<'_>,
    runtime: &Runtime,
    scoping: &Scoping,
) -> Option<Probe> {
    let create = TOP
        .iter()
        .filter(|shape| matches!(shape.part, Part::Create | Part::CreateFixed))
        .collect::<Vec<_>>();
    let candidates: Vec<SymbolId> = pieces
        .pieces
        .iter()
        .filter(|piece| create.iter().any(|shape| shape.hash == piece.print.hash))
        .flat_map(|piece| {
            let shape = create.iter().find(|shape| shape.hash == piece.print.hash);
            let index = shape.and_then(|shape| {
                shape
                    .external
                    .iter()
                    .position(|part| *part == Part::SetProto)
            });
            index.and_then(|index| {
                piece
                    .print
                    .external
                    .iter()
                    .nth(index)
                    .map(|(symbol, _)| symbol)
            })
        })
        .collect();
    let first = *candidates.first()?;
    candidates
        .iter()
        .all(|symbol| *symbol == first)
        .then(|| probe_of(first, program, runtime, scoping))
        .flatten()
}

fn alias_source(
    symbol: SymbolId,
    program: &Program<'_>,
    runtime: &Runtime,
    scoping: &Scoping,
) -> Option<SymbolId> {
    program
        .body
        .iter()
        .take(runtime.opaque_at)
        .filter_map(|statement| match statement {
            Statement::VariableDeclaration(declaration) => Some(declaration),
            _ => None,
        })
        .flat_map(|declaration| declaration.declarations.iter())
        .find(|declarator| {
            matches!(&declarator.id, BindingPattern::BindingIdentifier(id) if id.symbol_id.get() == Some(symbol))
        })
        .and_then(|declarator| match declarator.init.as_ref()?.without_parentheses() {
            Expression::Identifier(id) => scoping.get_reference(id.reference_id.get()?).symbol_id(),
            _ => None,
        })
        .filter(|source| scoping.symbol_scope_id(*source) == scoping.root_scope_id())
}

struct Count<'s> {
    symbol: SymbolId,
    scoping: &'s Scoping,
    writes: bool,
    found: usize,
}

impl<'a> VisitJs<'a> for Count<'_> {
    untwist_core::hooks!(visit_identifier_reference);

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let Some(reference) = it
            .reference_id
            .get()
            .map(|id| self.scoping.get_reference(id))
        else {
            return;
        };
        if reference.symbol_id() == Some(self.symbol) && (!self.writes || reference.is_write()) {
            self.found += 1;
        }
    }
}

fn writes_in(statement: &Statement<'_>, symbol: SymbolId, scoping: &Scoping) -> usize {
    let mut count = Count {
        symbol,
        scoping,
        writes: true,
        found: 0,
    };
    count.visit_statement(statement);
    count.found
}

pub fn reads_in(statement: &Statement<'_>, symbol: SymbolId, scoping: &Scoping) -> usize {
    let mut count = Count {
        symbol,
        scoping,
        writes: false,
        found: 0,
    };
    count.visit_statement(statement);
    count.found
}
