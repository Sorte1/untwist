use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_span::GetSpan;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::pass::Cx;

use super::chain::Uses;
use super::runtime::{Key, Runtime};

const OWN_PREFIX: &str = "$jscomp$";

struct Symbols<'s> {
    scoping: &'s Scoping,
    found: FxHashSet<SymbolId>,
}

impl<'a> Visit<'a> for Symbols<'_> {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let symbol = it
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id());
        if let Some(symbol) = symbol {
            self.found.insert(symbol);
        }
        walk::walk_identifier_reference(self, it);
    }
}

fn declarator_symbol(declarator: &VariableDeclarator<'_>) -> Option<SymbolId> {
    match &declarator.id {
        BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
        _ => None,
    }
}

fn own_helper(statement: &Statement<'_>, scoping: &Scoping) -> bool {
    let Statement::VariableDeclaration(declaration) = statement else {
        return false;
    };
    declaration.declarations.iter().all(|declarator| {
        let unread = declarator_symbol(declarator)
            .is_some_and(|symbol| scoping.get_resolved_reference_ids(symbol).is_empty());
        let named = matches!(&declarator.id, BindingPattern::BindingIdentifier(id)
            if id.name.as_str().starts_with(OWN_PREFIX));
        let function = declarator
            .init
            .as_ref()
            .is_some_and(super::namespace::is_function);
        unread && named && function
    })
}

struct Plan {
    candidates: Vec<usize>,
    statements: FxHashSet<oxc_span::Span>,
    symbols: FxHashSet<SymbolId>,
}

fn candidate_key(key: &Key, plan: &Plan, runtime: &Runtime) -> bool {
    plan.candidates.iter().any(|index| {
        runtime
            .definitions
            .get(*index)
            .is_some_and(|definition| definition.key == *key)
    })
}

fn plan(runtime: &Runtime) -> Plan {
    let candidates: Vec<usize> = (0..runtime.definitions.len())
        .filter(|index| runtime.trusted(&runtime.definitions[*index]))
        .collect();
    let statements = candidates
        .iter()
        .filter(|index| matches!(runtime.definitions[**index].key, Key::Path(_)))
        .map(|index| runtime.definitions[*index].span)
        .collect();
    let symbols = candidates
        .iter()
        .filter_map(|index| match runtime.definitions[*index].key {
            Key::Symbol(symbol) => Some(symbol),
            Key::Path(_) => None,
        })
        .collect();
    Plan {
        candidates,
        statements,
        symbols,
    }
}

struct Reads {
    keys: Vec<Key>,
    namespace: bool,
}

fn kept_reads(program: &Program<'_>, runtime: &Runtime, plan: &Plan, scoping: &Scoping) -> Reads {
    let mut reads = Reads {
        keys: Vec::new(),
        namespace: false,
    };
    let mut symbols = Symbols {
        scoping,
        found: FxHashSet::default(),
    };
    for statement in &program.body {
        if plan.statements.contains(&statement.span()) || own_helper(statement, scoping) {
            continue;
        }
        if let Some(root) = runtime.namespace {
            if is_namespace(statement, root) {
                continue;
            }
            let mut uses = Uses::new(root, scoping);
            uses.visit_statement(statement);
            reads.namespace |= uses.counted > 0;
            reads
                .keys
                .extend(uses.reads.iter().map(|read| runtime.resolve_path(read)));
            reads.keys.extend(
                uses.writes
                    .iter()
                    .filter_map(|write| write.rsplit_once('.'))
                    .map(|(parent, _)| runtime.resolve_path(parent)),
            );
            continue;
        }
        visit_kept(statement, plan, &mut symbols);
    }
    reads
        .keys
        .extend(symbols.found.into_iter().map(Key::Symbol));
    reads
}

fn visit_kept<'a>(statement: &Statement<'a>, plan: &Plan, symbols: &mut Symbols<'_>) {
    match statement {
        Statement::FunctionDeclaration(function)
            if function
                .id
                .as_ref()
                .and_then(|id| id.symbol_id.get())
                .is_some_and(|symbol| plan.symbols.contains(&symbol)) => {}
        Statement::VariableDeclaration(declaration) => {
            for declarator in &declaration.declarations {
                let swept = declarator_symbol(declarator)
                    .is_some_and(|symbol| plan.symbols.contains(&symbol));
                if !swept {
                    symbols.visit_variable_declarator(declarator);
                }
            }
        }
        other => symbols.visit_statement(other),
    }
}

fn is_namespace(statement: &Statement<'_>, root: SymbolId) -> bool {
    matches!(statement, Statement::VariableDeclaration(declaration)
        if declaration.declarations.iter().any(|declarator| declarator_symbol(declarator) == Some(root)))
}

fn live(runtime: &Runtime, plan: &Plan, reads: Vec<Key>) -> FxHashSet<usize> {
    let mut live = FxHashSet::default();
    let mut queue = reads;
    while let Some(key) = queue.pop() {
        if !candidate_key(&key, plan, runtime) {
            continue;
        }
        let indices: Vec<usize> = (0..runtime.definitions.len())
            .filter(|index| runtime.definitions[*index].key == key)
            .collect();
        for index in indices {
            if live.insert(index) {
                queue.extend(runtime.definitions[index].deps.iter().cloned());
                queue.extend(members(runtime, plan, &key));
            }
        }
    }
    live
}

fn members(runtime: &Runtime, plan: &Plan, key: &Key) -> Vec<Key> {
    let Key::Path(parent) = key else {
        return Vec::new();
    };
    plan.candidates
        .iter()
        .filter_map(|index| match &runtime.definitions[*index].key {
            Key::Path(path) if super::runtime::extends(path, parent) => {
                Some(Key::Path(path.clone()))
            }
            _ => None,
        })
        .collect()
}

fn dead_symbols(runtime: &Runtime, plan: &Plan, live: &FxHashSet<usize>) -> FxHashSet<SymbolId> {
    plan.candidates
        .iter()
        .filter(|index| !live.contains(index))
        .filter_map(|index| match runtime.definitions[*index].key {
            Key::Symbol(symbol) => Some(symbol),
            Key::Path(_) => None,
        })
        .collect()
}

fn dead_spans(
    runtime: &Runtime,
    plan: &Plan,
    live: &FxHashSet<usize>,
) -> FxHashSet<oxc_span::Span> {
    plan.candidates
        .iter()
        .filter(|index| !live.contains(index))
        .filter(|index| matches!(runtime.definitions[**index].key, Key::Path(_)))
        .map(|index| runtime.definitions[*index].span)
        .collect()
}

fn keep_declarators(
    declaration: &mut VariableDeclaration<'_>,
    dead: &FxHashSet<SymbolId>,
) -> usize {
    let before = declaration.declarations.len();
    declaration.declarations.retain(|declarator| {
        !declarator_symbol(declarator).is_some_and(|symbol| dead.contains(&symbol))
    });
    before - declaration.declarations.len()
}

pub fn sweep<'a>(program: &mut Program<'a>, runtime: &Runtime, cx: &mut Cx<'a, '_>) -> usize {
    let plan = plan(runtime);
    if plan.candidates.is_empty() {
        return 0;
    }
    let scoping = cx.scoping();
    let reads = kept_reads(program, runtime, &plan, scoping);
    let namespace_needed = reads.namespace;
    let live = live(runtime, &plan, reads.keys);
    let symbols = dead_symbols(runtime, &plan, &live);
    let spans = dead_spans(runtime, &plan, &live);
    let paths_left = plan.candidates.iter().any(|index| {
        live.contains(index) && matches!(runtime.definitions[*index].key, Key::Path(_))
    });
    let untrusted_paths = runtime
        .definitions
        .iter()
        .any(|definition| matches!(definition.key, Key::Path(_)) && !runtime.trusted(definition));
    let drop_namespace =
        runtime.namespace.is_some() && !namespace_needed && !paths_left && !untrusted_paths;
    let own: Vec<bool> = program
        .body
        .iter()
        .map(|statement| own_helper(statement, scoping))
        .collect();
    let old = std::mem::replace(&mut program.body, AVec::new_in(&*cx));
    let mut removed = 0;
    for (mut statement, own) in old.into_iter().zip(own) {
        let span = statement.span();
        let namespace = runtime
            .namespace
            .is_some_and(|root| is_namespace(&statement, root));
        let gone = spans.contains(&span)
            || (runtime.namespace.is_some() && own)
            || (namespace && drop_namespace);
        let gone = gone || swept_function(&statement, &symbols);
        if gone {
            removed += 1;
            continue;
        }
        if let Statement::VariableDeclaration(declaration) = &mut statement {
            removed += keep_declarators(declaration, &symbols);
            if declaration.declarations.is_empty() {
                continue;
            }
        }
        program.body.push(statement);
    }
    removed
}

fn swept_function(statement: &Statement<'_>, dead: &FxHashSet<SymbolId>) -> bool {
    matches!(statement, Statement::FunctionDeclaration(function)
        if function.id.as_ref().and_then(|id| id.symbol_id.get()).is_some_and(|symbol| dead.contains(&symbol)))
}
