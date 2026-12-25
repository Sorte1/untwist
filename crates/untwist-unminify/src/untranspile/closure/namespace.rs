use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::operator::{AssignmentOperator, LogicalOperator};
use oxc_syntax::symbol::SymbolId;

use super::super::fingerprint;
use super::chain::{member_path, resolves_to};
use super::escapes::Escapes;
use super::prints::{self, CAP};
use super::runtime::{extends, Definition, Key, Runtime, Trust};
use super::walk::Walk;
use untwist_core::visit_js::VisitJs;

const NAMESPACE: &str = "$jscomp";

fn namespace_symbol(statement: &Statement<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    let [declarator] = declaration.declarations.as_slice() else {
        return None;
    };
    let BindingPattern::BindingIdentifier(id) = &declarator.id else {
        return None;
    };
    if declaration.kind != VariableDeclarationKind::Var || id.name.as_str() != NAMESPACE {
        return None;
    }
    let symbol = id.symbol_id.get()?;
    let Some(Expression::LogicalExpression(logical)) = declarator
        .init
        .as_ref()
        .map(Expression::without_parentheses)
    else {
        return None;
    };
    let reads_itself = matches!(logical.left.without_parentheses(),
        Expression::Identifier(left) if resolves_to(left, symbol, scoping));
    let empty = matches!(logical.right.without_parentheses(),
        Expression::ObjectExpression(object) if object.properties.is_empty());
    (logical.operator == LogicalOperator::Or && reads_itself && empty).then_some(symbol)
}

pub fn definition_parts<'k, 'a>(
    statement: &'k Statement<'a>,
    root: SymbolId,
    scoping: &Scoping,
) -> Option<(String, &'k Expression<'a>)> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = statement.expression.without_parentheses()
    else {
        return None;
    };
    if assign.operator != AssignmentOperator::Assign {
        return None;
    }
    let AssignmentTarget::StaticMemberExpression(member) = &assign.left else {
        return None;
    };
    Some((member_path(member, root, scoping)?, &assign.right))
}

fn is_empty_object(expression: &Expression<'_>) -> bool {
    matches!(expression.without_parentheses(),
        Expression::ObjectExpression(object) if object.properties.is_empty())
}

pub fn is_function(expression: &Expression<'_>) -> bool {
    matches!(
        expression.without_parentheses(),
        Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_)
    )
}

pub fn print_of(
    value: &Expression<'_>,
    root: SymbolId,
    scoping: &Scoping,
) -> Option<fingerprint::Print> {
    let print = fingerprint::of_expression(value, None, scoping.root_scope_id(), scoping, CAP)?;
    let only_root = print.external.iter().all(|(symbol, _)| symbol == root);
    only_root.then_some(print)
}

struct Gathered {
    definitions: Vec<Definition>,
    writes: Vec<String>,
    escapes: Vec<String>,
    counted: usize,
    dirty: bool,
}

pub fn identify(program: &Program<'_>, scoping: &Scoping) -> Option<Runtime> {
    let root = program
        .body
        .iter()
        .find_map(|statement| namespace_symbol(statement, scoping))?;
    if !scoping.symbol_redeclarations(root).is_empty() {
        return None;
    }
    let gathered = gather(program, root, scoping);
    let total = scoping.get_resolved_reference_ids(root).len();
    if gathered.dirty || gathered.counted + 1 != total {
        return None;
    }
    let mut runtime = Runtime {
        namespace: Some(root),
        definitions: gathered.definitions,
        opaque_at: 0,
        known_end: 0,
        partly_known: rustc_hash::FxHashSet::default(),
        user: rustc_hash::FxHashSet::default(),
    };
    refuse_rewritten(&mut runtime, &gathered.writes);
    refuse_escaped(&mut runtime, &gathered.escapes);
    resolve_prefixes(&mut runtime);
    runtime.settle();
    Some(runtime)
}

fn gather(program: &Program<'_>, root: SymbolId, scoping: &Scoping) -> Gathered {
    let mut gathered = Gathered {
        definitions: Vec::new(),
        writes: Vec::new(),
        escapes: Vec::new(),
        counted: 0,
        dirty: false,
    };
    for (at, statement) in program.body.iter().enumerate() {
        if namespace_symbol(statement, scoping) == Some(root) {
            continue;
        }
        let mut uses = Walk::uses(root, scoping);
        match definition_parts(statement, root, scoping) {
            Some((path, value)) => {
                uses.visit_expression(value);
                uses.counted += 1;
                let defined = definition(at, statement, (path, value), root, scoping, &uses);
                if defined.known {
                    uses.writes.clear();
                }
                gathered.definitions.push(defined);
            }
            None => {
                uses.visit_statement(statement);
                let mut escapes = Escapes::new(root, scoping);
                escapes.visit_statement(statement);
                gathered.escapes.extend(escapes.paths);
            }
        }
        gathered.counted += uses.counted;
        gathered.dirty |= uses.dirty;
        gathered.writes.extend(uses.writes);
    }
    gathered
}

fn definition(
    at: usize,
    statement: &Statement<'_>,
    (path, value): (String, &Expression<'_>),
    root: SymbolId,
    scoping: &Scoping,
    uses: &Walk<'_, '_>,
) -> Definition {
    let print = print_of(value, root, scoping);
    let known = print
        .as_ref()
        .is_some_and(|print| prints::named(&path, print.hash));
    match &print {
        Some(print) => {
            prints::record(|| format!("named {path} {:#034x} tokens {}", print.hash, print.tokens))
        }
        None => prints::record(|| format!("unprinted {path}")),
    }
    let role = prints::role_of_path(&path);
    let parent = path
        .rsplit_once('.')
        .map(|(parent, _)| Key::Path(parent.to_string()));
    Definition {
        deps: uses
            .reads
            .iter()
            .map(|read| Key::Path(read.clone()))
            .chain(parent)
            .collect(),
        key: Key::Path(path),
        at,
        span: oxc_span::GetSpan::span(statement),
        eager: !is_function(value) && !is_empty_object(value),
        hoisted: false,
        known,
        recognised: known,
        role,
        trust: Trust::Unknown,
        hash: print.map_or(0, |print| print.hash),
    }
}

fn resolve_prefixes(runtime: &mut Runtime) {
    for index in 0..runtime.definitions.len() {
        let deps: Vec<Key> = runtime.definitions[index]
            .deps
            .iter()
            .map(|dep| match dep {
                Key::Path(read) => runtime.resolve_path(read),
                other => other.clone(),
            })
            .collect();
        runtime.definitions[index].deps = deps;
    }
}

fn paths(runtime: &Runtime) -> impl Iterator<Item = (&String, bool)> + '_ {
    runtime
        .definitions
        .iter()
        .filter_map(|definition| match &definition.key {
            Key::Path(path) => Some((path, definition.known)),
            Key::Symbol(_) => None,
        })
}

fn refused(runtime: &Runtime, definition: &Definition, writes: &[String]) -> bool {
    let Key::Path(path) = &definition.key else {
        return false;
    };
    let twice = paths(runtime).filter(|(other, _)| *other == path).count() > 1
        && paths(runtime).any(|(other, known)| !known && other == path);
    let nested = writes.iter().any(|write| write == path);
    let extended = definition.eager
        && (writes.iter().any(|write| extends(write, path))
            || paths(runtime).any(|(other, known)| !known && extends(other, path)));
    twice || nested || extended
}

fn refuse_rewritten(runtime: &mut Runtime, writes: &[String]) {
    let flags: Vec<bool> = runtime
        .definitions
        .iter()
        .map(|definition| refused(runtime, definition, writes))
        .collect();
    for (definition, refuse) in runtime.definitions.iter_mut().zip(flags) {
        if refuse {
            definition.known = false;
        }
    }
}

fn refuse_escaped(runtime: &mut Runtime, escapes: &[String]) {
    for definition in &mut runtime.definitions {
        let Key::Path(path) = &definition.key else {
            continue;
        };
        if escapes.iter().any(|escaped| extends(path, escaped)) {
            definition.known = false;
        }
    }
}
