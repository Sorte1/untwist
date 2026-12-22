use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::semantic::is_shared_global;

use super::namespace::is_function;
use super::runtime::{Definition, Key, Runtime, Trust};
use super::walk::Walk;

struct Candidate {
    at: usize,
    span: Span,
    reads: FxHashSet<SymbolId>,
}

pub fn is_literal(expression: &Expression<'_>) -> bool {
    match expression.without_parentheses() {
        Expression::NullLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::StringLiteral(_) => true,
        Expression::UnaryExpression(unary) => {
            matches!(unary.argument, Expression::NumericLiteral(_))
        }
        _ => false,
    }
}

fn removable_name(symbol: SymbolId, scoping: &Scoping) -> bool {
    scoping.symbol_redeclarations(symbol).is_empty()
        && !is_shared_global(scoping.symbol_name(symbol))
}

fn inert_declarator(declarator: &VariableDeclarator<'_>) -> Option<SymbolId> {
    let BindingPattern::BindingIdentifier(id) = &declarator.id else {
        return None;
    };
    declarator
        .init
        .as_ref()
        .is_none_or(|init| is_function(init) || is_literal(init))
        .then(|| id.symbol_id.get())
        .flatten()
}

fn candidates(program: &Program<'_>, scoping: &Scoping) -> FxHashMap<SymbolId, Candidate> {
    let mut found = FxHashMap::default();
    for (at, statement) in program.body.iter().enumerate() {
        let span = statement.span();
        match statement {
            Statement::FunctionDeclaration(function) => {
                let mut walk = Walk::symbols(scoping);
                walk.visit_statement(statement);
                let reads = walk.found;
                if let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get()) {
                    found.insert(symbol, Candidate { at, span, reads });
                }
            }
            Statement::VariableDeclaration(declaration)
                if declaration.kind == VariableDeclarationKind::Var =>
            {
                for declarator in &declaration.declarations {
                    if let Some(symbol) = inert_declarator(declarator) {
                        let mut walk = Walk::symbols(scoping);
                        walk.visit_variable_declarator(declarator);
                        let reads = walk.found;
                        found.insert(symbol, Candidate { at, span, reads });
                    }
                }
            }
            _ => {}
        }
    }
    found.retain(|symbol, _| removable_name(*symbol, scoping));
    found
}

fn read_by_removed(
    program: &Program<'_>,
    removed: &FxHashSet<Span>,
    scoping: &Scoping,
) -> Vec<SymbolId> {
    let mut walk = Walk::symbols(scoping);
    for statement in &program.body {
        if removed.contains(&statement.span()) {
            walk.visit_statement(statement);
        }
    }
    walk.found.into_iter().collect()
}

pub fn definitions(
    program: &Program<'_>,
    runtime: &Runtime,
    removed: &FxHashSet<Span>,
    scoping: &Scoping,
) -> Vec<Definition> {
    if removed.is_empty() {
        return Vec::new();
    }
    let mut candidates = candidates(program, scoping);
    let mut pending = read_by_removed(program, removed, scoping);
    let mut out = Vec::new();
    while let Some(symbol) = pending.pop() {
        let Some(candidate) = candidates.remove(&symbol) else {
            continue;
        };
        pending.extend(candidate.reads.iter().copied());
        let key = Key::Symbol(symbol);
        if runtime.ready(&key).is_some() {
            continue;
        }
        out.push(Definition {
            key,
            at: candidate.at,
            span: candidate.span,
            eager: false,
            hoisted: false,
            known: true,
            recognised: true,
            deps: candidate.reads.into_iter().map(Key::Symbol).collect(),
            role: None,
            trust: Trust::Ready(candidate.at),
            hash: 0,
        });
    }
    out
}
