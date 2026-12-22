use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::semantic::{is_shared_global, scope_hazard};

use super::runtime::{Definition, Key, Runtime};
use super::sweep::{declarator_symbol, own_helper};
use super::walk::Walk;
use super::{class_roles, gen_roles, global_reads, orphans};

struct Defined {
    symbols: FxHashSet<SymbolId>,
    statements: FxHashSet<usize>,
}

impl Defined {
    fn of(definitions: &[Definition]) -> Self {
        Self {
            symbols: definitions
                .iter()
                .filter_map(|definition| match definition.key {
                    Key::Symbol(symbol) => Some(symbol),
                    Key::Path(_) => None,
                })
                .collect(),
            statements: definitions.iter().map(|definition| definition.at).collect(),
        }
    }

    fn whole(&self, at: usize, statement: &Statement<'_>) -> bool {
        self.statements.contains(&at)
            && match statement {
                Statement::VariableDeclaration(declaration) => {
                    declaration.declarations.iter().all(|declarator| {
                        declarator_symbol(declarator)
                            .is_some_and(|symbol| self.symbols.contains(&symbol))
                    })
                }
                _ => true,
            }
    }

    fn spans(&self, program: &Program<'_>) -> Vec<Span> {
        program
            .body
            .iter()
            .enumerate()
            .filter(|(at, statement)| self.whole(*at, statement))
            .map(|(_, statement)| statement.span())
            .collect()
    }
}

fn unread_helper(statement: &Statement<'_>, scoping: &Scoping) -> bool {
    let shared = matches!(statement, Statement::VariableDeclaration(declaration)
    if declaration.declarations.iter().any(|declarator| {
        declarator_symbol(declarator)
            .is_some_and(|symbol| is_shared_global(scoping.symbol_name(symbol)))
    }));
    !shared && own_helper(statement, scoping)
}

fn renamed_definitions(
    program: &Program<'_>,
    runtime: &Runtime,
    scoping: &Scoping,
) -> Vec<Definition> {
    if runtime.namespace.is_some() {
        return Vec::new();
    }
    let generators = gen_roles::identify(program, runtime, scoping)
        .map(|roles| roles.definitions)
        .unwrap_or_default();
    let classes = class_roles::identify(program, runtime, scoping)
        .map(|found| found.definitions)
        .unwrap_or_default();
    generators.into_iter().chain(classes).collect()
}

fn symbols_in(statement: &Statement<'_>, scoping: &Scoping) -> FxHashSet<SymbolId> {
    let mut walk = Walk::symbols(scoping);
    walk.visit_statement(statement);
    walk.found
}

fn declared(program: &Program<'_>, spans: &FxHashSet<Span>) -> FxHashSet<SymbolId> {
    program
        .body
        .iter()
        .filter(|statement| spans.contains(&statement.span()))
        .flat_map(names_of)
        .collect()
}

fn names_of(statement: &Statement<'_>) -> Vec<SymbolId> {
    match statement {
        Statement::FunctionDeclaration(function) => function
            .id
            .as_ref()
            .and_then(|id| id.symbol_id.get())
            .into_iter()
            .collect(),
        Statement::VariableDeclaration(declaration) => declaration
            .declarations
            .iter()
            .filter_map(declarator_symbol)
            .collect(),
        _ => Vec::new(),
    }
}

fn declares_any(statement: &Statement<'_>, symbols: &FxHashSet<SymbolId>) -> bool {
    names_of(statement)
        .iter()
        .any(|symbol| symbols.contains(symbol))
}

fn dead_spans(
    program: &Program<'_>,
    runtime: &Runtime,
    removed: &FxHashSet<Span>,
    scoping: &Scoping,
) -> Vec<Span> {
    let defined = Defined::of(&orphans::definitions(program, runtime, removed, scoping));
    let (mut waiting, kept): (Vec<_>, Vec<_>) = program
        .body
        .iter()
        .enumerate()
        .filter(|(_, statement)| !removed.contains(&statement.span()))
        .partition(|(at, statement)| defined.whole(*at, statement));
    if waiting.is_empty() {
        return Vec::new();
    }
    let mut live: FxHashSet<SymbolId> = kept
        .iter()
        .flat_map(|(_, statement)| symbols_in(statement, scoping))
        .collect();
    loop {
        let (woken, asleep): (Vec<_>, Vec<_>) = waiting
            .into_iter()
            .partition(|(_, statement)| declares_any(statement, &live));
        waiting = asleep;
        if woken.is_empty() {
            break;
        }
        live.extend(
            woken
                .iter()
                .flat_map(|(_, statement)| symbols_in(statement, scoping)),
        );
    }
    waiting
        .into_iter()
        .map(|(_, statement)| statement.span())
        .collect()
}

pub fn spans(
    program: &Program<'_>,
    runtime: &Runtime,
    removed: &FxHashSet<Span>,
    scoping: &Scoping,
) -> FxHashSet<Span> {
    if scope_hazard(scoping).is_some() {
        return FxHashSet::default();
    }
    let renamed = Defined::of(&renamed_definitions(program, runtime, scoping)).spans(program);
    let recognised: FxHashSet<Span> = runtime
        .trusted_spans()
        .into_iter()
        .chain(removed.iter().copied())
        .chain(renamed)
        .filter(|span| !span.is_unspanned())
        .collect();
    let unread: FxHashSet<Span> = program
        .body
        .iter()
        .filter(|statement| unread_helper(statement, scoping))
        .map(GetSpan::span)
        .chain(dead_spans(program, runtime, removed, scoping))
        .filter(|span| !span.is_unspanned() && !recognised.contains(span))
        .collect();
    if global_reads::may_reach(program, &declared(program, &unread), &recognised, scoping) {
        return recognised;
    }
    recognised.into_iter().chain(unread).collect()
}
