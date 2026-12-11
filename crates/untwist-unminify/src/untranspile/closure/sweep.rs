use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::GetSpan;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::pass::Cx;
use untwist_core::semantic::is_shared_global;

use super::runtime::{Key, Runtime};
use super::walk::Walk;

const OWN_PREFIX: &str = "$jscomp$";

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

fn trusted<'r>(runtime: &'r Runtime) -> impl Iterator<Item = (usize, &'r Key)> + 'r {
    runtime
        .definitions
        .iter()
        .enumerate()
        .filter(|(_, definition)| runtime.trusted(definition))
        .map(|(index, definition)| (index, &definition.key))
}

fn trusted_span(runtime: &Runtime, span: oxc_span::Span) -> bool {
    trusted(runtime)
        .any(|(index, key)| matches!(key, Key::Path(_)) && runtime.definitions[index].span == span)
}

fn trusted_symbol(runtime: &Runtime, symbol: SymbolId) -> bool {
    trusted(runtime).any(|(_, key)| *key == Key::Symbol(symbol))
}

struct Reads {
    keys: Vec<Key>,
    namespace: bool,
}

fn kept_reads(
    program: &Program<'_>,
    runtime: &Runtime,
    removed: &FxHashSet<oxc_span::Span>,
    scoping: &Scoping,
) -> Reads {
    let mut reads = Reads {
        keys: Vec::new(),
        namespace: false,
    };
    let mut symbols = Walk::symbols(scoping).skipping(removed);
    for statement in &program.body {
        if trusted_span(runtime, statement.span()) || own_helper(statement, scoping) {
            continue;
        }
        if let Some(root) = runtime.namespace {
            if is_namespace(statement, root) {
                continue;
            }
            let mut uses = Walk::uses(root, scoping).skipping(removed);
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
        visit_kept(statement, runtime, &mut symbols);
    }
    reads
        .keys
        .extend(symbols.found.into_iter().map(Key::Symbol));
    reads.keys.extend(shared_keys(runtime, scoping));
    reads.namespace |= runtime
        .namespace
        .is_some_and(|root| is_shared_global(scoping.symbol_name(root)));
    reads
}

fn shared_keys(runtime: &Runtime, scoping: &Scoping) -> Vec<Key> {
    let namespace_shared = runtime
        .namespace
        .is_some_and(|root| is_shared_global(scoping.symbol_name(root)));
    trusted(runtime)
        .filter(|(_, key)| match key {
            Key::Symbol(symbol) => is_shared_global(scoping.symbol_name(*symbol)),
            Key::Path(_) => namespace_shared,
        })
        .map(|(_, key)| key.clone())
        .collect()
}

fn visit_kept<'a>(statement: &Statement<'a>, runtime: &Runtime, symbols: &mut Walk<'_, '_>) {
    match statement {
        Statement::FunctionDeclaration(function)
            if function
                .id
                .as_ref()
                .and_then(|id| id.symbol_id.get())
                .is_some_and(|symbol| trusted_symbol(runtime, symbol)) => {}
        Statement::VariableDeclaration(declaration) => {
            for declarator in &declaration.declarations {
                let swept = declarator_symbol(declarator)
                    .is_some_and(|symbol| trusted_symbol(runtime, symbol));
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

struct Live(Vec<bool>);

impl Live {
    fn insert(&mut self, index: usize) -> bool {
        match self.0.get_mut(index) {
            Some(seen) if !*seen => {
                *seen = true;
                true
            }
            _ => false,
        }
    }

    fn contains(&self, index: &usize) -> bool {
        self.0.get(*index).copied().unwrap_or(false)
    }
}

fn live(runtime: &Runtime, reads: Vec<Key>) -> Live {
    let mut live = Live(vec![false; runtime.definitions.len()]);
    let mut queue = reads;
    while let Some(key) = queue.pop() {
        if !trusted(runtime).any(|(_, trusted)| *trusted == key) {
            continue;
        }
        let indices: Vec<usize> = (0..runtime.definitions.len())
            .filter(|index| runtime.definitions[*index].key == key)
            .collect();
        for index in indices {
            if live.insert(index) {
                queue.extend(runtime.definitions[index].deps.iter().cloned());
                queue.extend(members(runtime, &key));
            }
        }
    }
    live
}

fn members(runtime: &Runtime, key: &Key) -> Vec<Key> {
    let Key::Path(parent) = key else {
        return Vec::new();
    };
    trusted(runtime)
        .filter_map(|(_, key)| match key {
            Key::Path(path) if super::runtime::extends(path, parent) => {
                Some(Key::Path(path.clone()))
            }
            _ => None,
        })
        .collect()
}

fn dead(runtime: &Runtime, live: &Live, wanted: &Key) -> bool {
    trusted(runtime).any(|(index, key)| key == wanted && !live.contains(&index))
}

fn dead_span(runtime: &Runtime, live: &Live, span: oxc_span::Span) -> bool {
    trusted(runtime).any(|(index, key)| {
        matches!(key, Key::Path(_))
            && runtime.definitions[index].span == span
            && !live.contains(&index)
    })
}

fn keep_declarators(
    declaration: &mut VariableDeclaration<'_>,
    runtime: &Runtime,
    live: &Live,
) -> usize {
    let before = declaration.declarations.len();
    declaration.declarations.retain(|declarator| {
        !declarator_symbol(declarator)
            .is_some_and(|symbol| dead(runtime, live, &Key::Symbol(symbol)))
    });
    before - declaration.declarations.len()
}

pub fn sweep<'a>(
    program: &mut Program<'a>,
    runtime: &Runtime,
    removed: &FxHashSet<oxc_span::Span>,
    cx: &mut Cx<'a, '_>,
) -> usize {
    if trusted(runtime).next().is_none() {
        return 0;
    }
    let scoping = cx.scoping();
    let reads = kept_reads(program, runtime, removed, scoping);
    let namespace_needed = reads.namespace;
    let live = live(runtime, reads.keys);
    let paths_left =
        trusted(runtime).any(|(index, key)| live.contains(&index) && matches!(key, Key::Path(_)));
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
    let mut swept = 0;
    for (mut statement, own) in old.into_iter().zip(own) {
        let namespace = runtime
            .namespace
            .is_some_and(|root| is_namespace(&statement, root));
        let gone = dead_span(runtime, &live, statement.span())
            || (runtime.namespace.is_some() && own)
            || (namespace && drop_namespace)
            || swept_function(&statement, runtime, &live);
        if gone {
            swept += 1;
            continue;
        }
        if let Statement::VariableDeclaration(declaration) = &mut statement {
            swept += keep_declarators(declaration, runtime, &live);
            if declaration.declarations.is_empty() {
                continue;
            }
        }
        program.body.push(statement);
    }
    swept
}

fn swept_function(statement: &Statement<'_>, runtime: &Runtime, live: &Live) -> bool {
    matches!(statement, Statement::FunctionDeclaration(function)
        if function.id.as_ref().and_then(|id| id.symbol_id.get())
            .is_some_and(|symbol| dead(runtime, live, &Key::Symbol(symbol))))
}
