use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::GetSpan;
use oxc_syntax::symbol::SymbolId;

use super::super::fingerprint::{self, Print};
use super::namespace::is_function;
use super::prints::{self, CAP};
use super::runtime::{Definition, Key, Runtime, Trust};

fn constant(symbol: SymbolId, print: &Print, scoping: &Scoping) -> bool {
    let writes = scoping
        .get_resolved_references(symbol)
        .filter(|reference| reference.is_write())
        .count();
    scoping.symbol_redeclarations(symbol).is_empty() && writes == print.own_writes as usize
}

fn named(symbol: SymbolId, scoping: &Scoping) -> String {
    scoping.symbol_name(symbol).to_string()
}

fn definition(
    (symbol, print): (SymbolId, Print),
    (at, span): (usize, oxc_span::Span),
    (eager, hoisted): (bool, bool),
    scoping: &Scoping,
) -> (Definition, &'static [u128]) {
    prints::record(|| {
        let external: Vec<String> = print
            .external
            .iter()
            .map(|(external, _)| named(external, scoping))
            .collect();
        format!(
            "renamed {} {:#034x} tokens {} external {external:?}",
            named(symbol, scoping),
            print.hash,
            print.tokens
        )
    });
    let known = prints::renamed(print.hash);
    let expected = known.map_or(&[][..], |known| known.external);
    let deps: Vec<Key> = print
        .external
        .iter()
        .map(|(external, _)| Key::Symbol(external))
        .collect();
    let fits = known.is_some() && deps.len() == expected.len() && constant(symbol, &print, scoping);
    let definition = Definition {
        key: Key::Symbol(symbol),
        at,
        span,
        eager,
        hoisted,
        known: fits,
        recognised: fits,
        deps,
        role: known.and_then(|known| known.role),
        trust: Trust::Unknown,
        hash: print.hash,
    };
    (definition, expected)
}

fn function_definition(
    at: usize,
    function: &Function<'_>,
    scoping: &Scoping,
) -> Option<(Definition, &'static [u128])> {
    let symbol = function.id.as_ref()?.symbol_id.get()?;
    let print = fingerprint::of_function(
        function,
        Some(symbol),
        scoping.root_scope_id(),
        scoping,
        CAP,
    )?;
    Some(definition(
        (symbol, print),
        (at, function.span),
        (false, true),
        scoping,
    ))
}

fn declarator_definition(
    at: usize,
    span: oxc_span::Span,
    declarator: &VariableDeclarator<'_>,
    scoping: &Scoping,
) -> Option<(Definition, &'static [u128])> {
    let BindingPattern::BindingIdentifier(id) = &declarator.id else {
        return None;
    };
    let symbol = id.symbol_id.get()?;
    let init = declarator.init.as_ref()?;
    let print =
        fingerprint::of_expression(init, Some(symbol), scoping.root_scope_id(), scoping, CAP)?;
    let eager = !is_function(init);
    Some(definition(
        (symbol, print),
        (at, span),
        (eager, false),
        scoping,
    ))
}

fn definitions_of(
    at: usize,
    statement: &Statement<'_>,
    scoping: &Scoping,
) -> Vec<(Definition, &'static [u128])> {
    match statement {
        Statement::FunctionDeclaration(function) => function_definition(at, function, scoping)
            .into_iter()
            .collect(),
        Statement::VariableDeclaration(declaration)
            if declaration.kind == VariableDeclarationKind::Var =>
        {
            declaration
                .declarations
                .iter()
                .filter_map(|declarator| {
                    declarator_definition(at, declaration.span(), declarator, scoping)
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

fn undefined_value(
    at: usize,
    span: oxc_span::Span,
    declarator: &VariableDeclarator<'_>,
    scoping: &Scoping,
) -> bool {
    declarator.init.is_some() && declarator_definition(at, span, declarator, scoping).is_none()
}

fn partly_known(program: &Program<'_>, scoping: &Scoping) -> rustc_hash::FxHashSet<usize> {
    program
        .body
        .iter()
        .enumerate()
        .filter(|(at, statement)| {
            matches!(statement, Statement::VariableDeclaration(declaration)
            if declaration.declarations.iter().any(|declarator| {
                undefined_value(*at, declaration.span, declarator, scoping)
            }))
        })
        .map(|(at, _)| at)
        .collect()
}

pub fn identify(program: &Program<'_>, scoping: &Scoping) -> Option<Runtime> {
    let mut found: Vec<(Definition, &'static [u128])> = Vec::new();
    for (at, statement) in program.body.iter().enumerate() {
        found.extend(definitions_of(at, statement, scoping));
    }
    if !found.iter().any(|(definition, _)| definition.known) {
        return None;
    }
    let (definitions, expected): (Vec<Definition>, Vec<&'static [u128]>) =
        found.into_iter().unzip();
    let mut runtime = Runtime {
        namespace: None,
        definitions,
        opaque_at: 0,
        known_end: 0,
        partly_known: partly_known(program, scoping),
        user: rustc_hash::FxHashSet::default(),
    };
    let fits: Vec<bool> = runtime
        .definitions
        .iter()
        .zip(&expected)
        .map(|(definition, expected)| runtime.hashes_match(&definition.deps, expected))
        .collect();
    for (definition, fit) in runtime.definitions.iter_mut().zip(fits) {
        definition.known &= fit;
    }
    runtime.settle();
    Some(runtime)
}
